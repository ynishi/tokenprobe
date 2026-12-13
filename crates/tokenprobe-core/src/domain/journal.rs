//! The position of each worktree's journal of HEAD kept before a tool call, and
//! what each journal says after it: the entries added since, or why there are
//! none (ADR-61, ADR-68, ADR-69).
//!
//! The module does not know git's words (the reflog, the setting that turns a
//! journal off): an edge translates them into these types. It does not decide
//! which entry makes a commit a call made, or which run made it. It hands the
//! outcomes of the journals on, apart from one another and with the position,
//! to the rule that works out links. A journal from which nothing was read as
//! added gives the call no span (ADR-61, ADR-72): [`JournalSpans::added`] gives
//! it no entry. Which entry adds a commit is decided in
//! [`crate::domain::link`], and so is which run made it.
//!
//! ```text
//! before the call                          after the call
//! (JournalId, JournalMark)+                JournalsNow: (JournalId, On | Unreadable)*
//!   NoPosition(Off | NoEntries | Unreadable)  only journals with no mark are used
//!   | Kept(Position { newest_at, newest })     |
//!    --HeadMarks::new-->                       |
//! HeadMarks ----------------------------------since(now, read)
//!                                              |  for each marked journal with a position:
//!                                              |    TailQuestion { journal, read_from } --read--> Tail
//!                                              |      Entries(..) | WorktreeGone | Off | Unreadable
//!                                              |    paired at once with the position that asked
//!                                              v
//!                                           JournalSpans
//!                                             marked (one or more):
//!                                               Kept { at, Added(..)
//!                                                          | NotRead(Lost(TooShort | EntryDiffers)
//!                                                                    | WorktreeGone | OffNow | Unreadable) }
//!                                               NoPosition(Off | NoEntries | Unreadable)  the mark's value
//!                                             unmarked: On | Unreadable
//!                                           added() -> PlacedEntry*   the entries read as
//!                                             added, each with its place
//!                                           readings() -> (JournalId, Read | Unread(why))*
//!                                             what each journal said for the call
//!
//! HeadMarks::taken_in(lasting) --> Here | Elsewhere   do the marks hold the journal of
//!                                                     the worktree that lasts?
//! ```
//!
//! Invariants:
//!
//! - A reading is paired only with the position that asked for it, and it is
//!   not kept or passed on before it is paired. A [`TailQuestion`] is asked by
//!   [`HeadMarks::since`] and by nothing else.
//! - A journal with no position has no question, and what it says holds no
//!   entry.
//! - A position is the number of the entries and the newest entry whole. A
//!   journal with no newest entry (turned off, no entry yet, or not told) has no
//!   position (ADR-61, ADR-69).
//! - A journal with a position is read once, and what it says, whichever it is,
//!   holds that position.
//! - A journal that cannot be read, or whose state cannot be told, before the
//!   call or after it, is one outcome of that journal and removes no other.
//! - The position holds only when the first entry read is equal, as a whole, to
//!   the entry kept. [`JournalEntry`]'s equality is the one comparison.
//! - What the journals said is in two parts: the journals that had a mark, at
//!   least one, and the journals that had none. A journal is in one part only.
//!   A new outcome is made by [`HeadMarks::since`] alone; [`JournalSpans::restore`]
//!   only puts back what was kept.
//! - A journal that had no position, a journal that had no mark, and a journal
//!   from which nothing was read as added ([`KeptOutcome::NotRead`]), give the
//!   call no span (ADR-61, ADR-72).
//! - What each journal says for the call, its position held or why nothing was
//!   read, is worked out once, by one private function; the entries added,
//!   [`JournalSpans::readings`] and the check of [`JournalSpans::restore`] are
//!   made from it. The module counts nothing (REQ-31: the counts are worked out
//!   over the sightings, in the module of links).
//! - Whether marks were taken in the repository asked after is
//!   [`HeadMarks::taken_in`] alone: the marks hold the journal named or they do
//!   not.
//! - The reasons a mark kept no position are listed once, in
//!   [`NoPositionAtMark`]; the mark and the outcome hold the same value.
//! - The place of the entry added at index `i` is [`JournalPlace::after`]`(i)` of
//!   the position, and [`JournalSpans::added`] gives each entry that place. An
//!   outcome holds entries added only when the place of the last one fits a
//!   [`JournalPlace`], which one private function states (`last_place`): a
//!   reading past it is `Unreadable` (ADR-70), and `restore` refuses one.
//!
//! Whether a set of marks was taken in the repository whose journals are asked
//! after the call is [`HeadMarks::taken_in`]'s, from one journal the edge names:
//! the journal of the worktree that lasts as long as the repository does. A
//! worktree removed during the call leaves that journal where it is, so a mark
//! of another repository and a mark of this one that lost a worktree are not
//! mistaken for each other.
//!
//! What the types do not close, and the edge keeps: a reading that starts from
//! another place than the one asked, a [`Tail`] of the wrong variant, a state of
//! a journal told differently in two places, a [`JournalId`] that stands for
//! another worktree (the journal of the worktree that lasts included), and a
//! [`HeadMarks`] and a [`JournalsNow`] that are of another moment: neither holds
//! a time, so it is for the edge to read the journals as they are now within the
//! hook after the call.
//!
//! Limits:
//!
//! - Two equal entries next to each other (two checkouts of one branch, two
//!   resets to one commit) are not told apart: read one entry early, the entry
//!   kept is counted as added; read one entry late, one equal entry is left out.
//! - When older entries expire during the call so that an equal entry comes to
//!   the position kept, the position is taken as held, and the entries before it
//!   are left out.
//! - A journal with no entry at the mark, turned off, or whose state could not be
//!   told, has no position: nothing added to it during the call is read. The
//!   first commit made in a worktree whose journal had no entry is not among the
//!   entries added for the call, so it is drawn from the call's output only.
//! - Places are counted from the oldest entry and move when older entries
//!   expire; a place names an entry only within one journal and one span.
//! - A reading whose entries added would be at places past the largest a place
//!   holds is taken as unreadable. No journal reaches it.
//! - A worktree that is removed and made again at one path has one
//!   [`JournalId`]; the comparison of the position usually finds it lost, and
//!   does not always.
//!
//! # Errors
//!
//! - [`JournalIdError::NotLowerHex`]: a stored text is not an id written by
//!   [`JournalId::to_hex`]. The file was edited or damaged, or the code that
//!   writes it is wrong; find which.
//! - [`HeadMarksError::Duplicate`] and [`JournalsNowError::Duplicate`]: the edge
//!   listed one worktree twice, or its way of making a [`JournalId`] gave two
//!   paths one id. Find where the id is made.
//! - [`JournalSpansError::Duplicate`]: a store holds one journal twice, or in
//!   both parts. [`HeadMarks::since`] makes no such value, so the file is
//!   damaged or the code that puts the outcomes back is wrong.
//! - [`JournalSpansError::PlaceOverflow`]: a store holds entries added past the
//!   largest place. [`HeadMarks::since`] makes no such value, so the file is
//!   damaged or the code that puts the outcomes back is wrong.
//!
//! No marks, and no marked journal among the outcomes, are not errors: the
//! argument types ([`NonEmpty`]) do not allow them.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use super::commit::JournalEntry;
use super::hex::{from_lower_hex, lower_hex};
use super::nonempty::NonEmpty;

/// The name of one worktree's journal of HEAD: the SHA-256 of the worktree's
/// path, made at the edge (ADR-64: an identifier that is not a path).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JournalId([u8; 32]);

impl JournalId {
    /// Wraps a SHA-256 digest made outside the domain.
    pub fn from_sha256(bytes: &[u8; 32]) -> Self {
        Self(*bytes)
    }

    /// The 32 bytes of the digest.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The digest as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        lower_hex(&self.0)
    }

    /// The id that `text` writes: exactly 64 lowercase hexadecimal characters, as
    /// [`JournalId::to_hex`] makes them. The one way a stored id is read back.
    ///
    /// # Errors
    ///
    /// [`JournalIdError::NotLowerHex`]: the text is not 64 characters of `0-9`
    /// and `a-f`.
    pub fn from_hex(text: &str) -> Result<Self, JournalIdError> {
        from_lower_hex::<32>(text)
            .map(Self)
            .ok_or(JournalIdError::NotLowerHex)
    }
}

/// Why a text is not the id of a journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum JournalIdError {
    /// The text is not exactly 64 characters, each one of `0-9` and `a-f`.
    #[error("a journal id is 64 characters, each one of 0-9 and a-f")]
    NotLowerHex,
}

/// The place of one entry in one journal: its number counted from the oldest
/// entry, the oldest being 1. The place of the newest entry is also the number
/// of entries. A place holds while no older entry expires; it names an entry
/// only within one journal and one span (ADR-68).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JournalPlace(NonZeroU64);

impl JournalPlace {
    /// The place with this number.
    pub fn new(place: NonZeroU64) -> Self {
        Self(place)
    }

    /// The number of the place, from 1.
    pub fn get(&self) -> NonZeroU64 {
        self.0
    }

    /// The place of an entry that comes after this one: `after(0)` is the next
    /// entry, `after(1)` the one after that. `None` only when the number would be
    /// larger than a place can hold, which no journal reaches.
    pub fn after(&self, index: u64) -> Option<JournalPlace> {
        let number = self.0.get().checked_add(index)?.checked_add(1)?;
        NonZeroU64::new(number).map(Self)
    }
}

/// Where a journal stood at the hook before a call (ADR-61, ADR-69): the number
/// of its entries, as the place of the newest, and the newest entry whole. A
/// commit alone is not a position: the journal can hold the same commit, and
/// the same entry, more than once.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Position {
    newest_at: JournalPlace,
    newest: JournalEntry,
}

impl Position {
    /// The position at which `newest` is the newest entry, at `newest_at`.
    pub fn new(newest_at: JournalPlace, newest: JournalEntry) -> Self {
        Self { newest_at, newest }
    }

    /// The place of the newest entry: the number of entries.
    pub fn newest_at(&self) -> JournalPlace {
        self.newest_at
    }

    /// The newest entry, whole.
    pub fn newest(&self) -> &JournalEntry {
        &self.newest
    }
}

/// What the hook before a call kept of one worktree's journal. Each worktree is
/// judged on its own: one that cannot be judged does not stop the others.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum JournalMark {
    /// No position was kept, for this reason. The same value is carried into
    /// the outcome as it is ([`MarkedOutcome::NoPosition`]).
    NoPosition(NoPositionAtMark),
    /// The journal is on, at this position.
    Kept(Position),
}

/// Why the mark kept no position: the one list of these reasons, held by the
/// mark and carried into the outcome unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NoPositionAtMark {
    /// The journal is turned off.
    Off,
    /// The journal is on and has no entry yet (its file is not there, or is
    /// there and empty). With no newest entry there is no position (ADR-61).
    NoEntries,
    /// The edge could not tell the state of the journal, or could not read its
    /// newest entry. Why is the edge's to report, not kept.
    Unreadable,
}

/// The marks of every worktree's journal of one repository, at the hook before
/// one call (ADR-61). Each journal once, at least one journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadMarks(BTreeMap<JournalId, JournalMark>);

impl HeadMarks {
    /// The marks, one per journal; there is at least one by the type of the
    /// argument (a repository has a worktree).
    ///
    /// # Errors
    ///
    /// [`HeadMarksError::Duplicate`]: one journal given twice.
    pub fn new(marks: NonEmpty<(JournalId, JournalMark)>) -> Result<HeadMarks, HeadMarksError> {
        by_journal(marks.as_slice().iter().cloned())
            .map(Self)
            .map_err(HeadMarksError::Duplicate)
    }

    /// The marks by journal; never empty.
    pub fn marks(&self) -> &BTreeMap<JournalId, JournalMark> {
        &self.0
    }

    /// Whether the marks were taken in the repository whose lasting journal is
    /// `lasting`: they were when they marked that journal, whatever the mark. The
    /// one place this is decided.
    ///
    /// `lasting` is the journal of the worktree that is there for as long as the
    /// repository is; which worktree that is, is the edge's knowledge. Another
    /// journal of the repository that is gone, or new, does not change the
    /// answer.
    pub fn taken_in(&self, lasting: &JournalId) -> MarkOrigin {
        if self.0.contains_key(lasting) {
            MarkOrigin::Here
        } else {
            MarkOrigin::Elsewhere
        }
    }

    /// What each journal says at the hook after the call: the one rule (ADR-61,
    /// ADR-68, ADR-69).
    ///
    /// For each journal that had a position, in the order of the identifiers,
    /// `read` is called once with where to read from, and what it answers is
    /// paired at once with that position:
    ///
    /// - `Tail::WorktreeGone`, `Tail::Off` and `Tail::Unreadable` are said as
    ///   [`KeptOutcome::NotRead`], with [`NotRead::WorktreeGone`],
    ///   [`NotRead::OffNow`] and [`NotRead::Unreadable`].
    /// - `Tail::Entries` with no entry: the journal does not reach the position
    ///   ([`KeptOutcome::NotRead`] with [`NotRead::Lost`] of [`Lost::TooShort`]).
    /// - `Tail::Entries` whose first entry is not equal, as a whole, to the
    ///   entry kept: [`KeptOutcome::NotRead`] with [`NotRead::Lost`] of
    ///   [`Lost::EntryDiffers`].
    /// - `Tail::Entries` whose first entry is the entry kept: the entries after
    ///   it, oldest first, are the entries added.
    ///
    /// A journal that had no position is not read: it says the reason its mark
    /// gave. A journal listed in `now` that had no mark is said as the state
    /// found; a journal listed in `now` that had a mark is not read from `now`,
    /// so the state given for it is not used.
    ///
    /// It makes no error: whatever cannot be read or told is the outcome of its
    /// journal.
    pub fn since(
        &self,
        now: &JournalsNow,
        mut read: impl FnMut(&TailQuestion) -> Tail,
    ) -> JournalSpans {
        let mut marked = BTreeMap::new();
        for (journal, mark) in &self.0 {
            let outcome = match mark {
                JournalMark::NoPosition(why) => MarkedOutcome::NoPosition(*why),
                JournalMark::Kept(position) => {
                    let question = TailQuestion {
                        journal: *journal,
                        from: position.newest_at,
                    };
                    MarkedOutcome::Kept {
                        at: position.newest_at,
                        outcome: judge(position, read(&question)),
                    }
                }
            };
            marked.insert(*journal, outcome);
        }
        let listed = &now.0;
        let unmarked = listed
            .iter()
            .filter(|(journal, _)| !self.0.contains_key(*journal))
            .map(|(journal, state)| (*journal, *state))
            .collect();
        JournalSpans { marked, unmarked }
    }
}

/// Whether a set of marks was taken in a given repository, as
/// [`HeadMarks::taken_in`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkOrigin {
    /// The marks hold the repository's lasting journal: they were taken here.
    Here,
    /// The marks do not hold it: they were taken in another repository.
    Elsewhere,
}

/// Why a set of marks cannot be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HeadMarksError {
    /// One journal is marked twice.
    #[error("a journal is marked twice")]
    Duplicate(JournalId),
}

/// What the edge found of a worktree's journal at the hook after a call, for a
/// worktree it listed. Kept as it is, in the outcome, for a journal with no mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NowState {
    /// The journal is on, with entries or none.
    On,
    /// The edge could not tell the state of the journal.
    Unreadable,
}

/// The journals of the worktrees there now, at the hook after a call, that are
/// on or whose state could not be told; a journal turned off is not listed.
/// Only the journals that have no mark are used: the value given for a marked
/// journal is never read, since a marked journal is read through its question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalsNow(BTreeMap<JournalId, NowState>);

impl JournalsNow {
    /// The journals found now, with their state; none given is an answer: no
    /// worktree keeps a journal now.
    ///
    /// # Errors
    ///
    /// [`JournalsNowError::Duplicate`]: one journal given twice, with the same
    /// state or not.
    pub fn new(journals: Vec<(JournalId, NowState)>) -> Result<JournalsNow, JournalsNowError> {
        by_journal(journals)
            .map(Self)
            .map_err(JournalsNowError::Duplicate)
    }

    /// The states by journal.
    pub fn journals(&self) -> &BTreeMap<JournalId, NowState> {
        &self.0
    }
}

/// Why a listing of the journals now cannot be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum JournalsNowError {
    /// One journal is listed twice.
    #[error("a journal is listed twice")]
    Duplicate(JournalId),
}

/// Where to read one journal from at the hook after a call: asked only by
/// [`HeadMarks::since`], for a journal that had a position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailQuestion {
    journal: JournalId,
    from: JournalPlace,
}

impl TailQuestion {
    /// The journal to read.
    pub fn journal(&self) -> &JournalId {
        &self.journal
    }

    /// The place of the first entry to read, to the newest, oldest first: the
    /// place of the newest entry kept.
    pub fn read_from(&self) -> JournalPlace {
        self.from
    }
}

/// What the edge found when it read one journal for a question. Each variant is
/// a state of the outside world, reported once by the reader; none is a check of
/// one answer against another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tail {
    /// The journal is on. The entries from the place asked to the newest, oldest
    /// first; none when the journal ends before that place, its file is not there
    /// or it is empty.
    Entries(Vec<JournalEntry>),
    /// The worktree of the journal is not there any more.
    WorktreeGone,
    /// The worktree is there and its journal is turned off.
    Off,
    /// The journal could not be read. Why is the edge's to report, not kept.
    Unreadable,
}

/// What a journal that had a mark says at the hook after a call (ADR-61, ADR-68,
/// ADR-69).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkedOutcome {
    /// The mark kept a position.
    Kept {
        /// The place of the newest entry at the mark (the number of its
        /// entries), kept whatever the outcome (ADR-64: each journal and its
        /// position).
        at: JournalPlace,
        /// What the journal said when it was read from that position.
        outcome: KeptOutcome,
    },
    /// The mark kept no position, for the reason the mark gave (the same value):
    /// nothing was read, and the call has no span in the journal (ADR-61).
    NoPosition(NoPositionAtMark),
}

/// What a journal that had a position says (ADR-61, ADR-68, ADR-72).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptOutcome {
    /// The position held. The entries added since, oldest first, none included;
    /// the entry at index `i` is at `at.after(i)`, which is never `None` for an
    /// outcome made or restored here.
    Added(Vec<JournalEntry>),
    /// Nothing was read as added, for this reason: the call has no span in the
    /// journal.
    NotRead(NotRead),
}

/// What a journal that had a position says when nothing was read as added from
/// it: the call has no span in it (ADR-61, ADR-68, ADR-72). The four stay apart
/// from one another, so they can be counted apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NotRead {
    /// The position was lost.
    Lost(Lost),
    /// The worktree of the journal is not there any more.
    WorktreeGone,
    /// The worktree is there and its journal is turned off now.
    OffNow,
    /// The journal could not be read: the edge failed to read it, and why is the
    /// edge's to report, not kept; or it was read and its entries added would
    /// lie at places past the largest a place holds, which is taken as not read
    /// (ADR-70). The other journals are kept as they are (ADR-64: the hook takes
    /// in what it can).
    Unreadable,
}

/// What was seen of a position that did not hold. Each is an observation, and
/// each has more than one cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lost {
    /// The journal, still on, ends before the position kept. Causes: older
    /// entries expired (`git reflog expire`, `gc`), entries were deleted, the
    /// journal's file was removed or emptied, the journal was made again with
    /// fewer entries, or the edge read another journal.
    TooShort,
    /// The entry at the position kept is not the one kept. Causes: older entries
    /// expired so that the places moved, entries were deleted or the journal was
    /// rewritten, the journal was made again, or the edge read from a place one
    /// off or read another journal.
    EntryDiffers,
}

/// What every journal said at the hook after one call, in two parts: the
/// journals that had a mark, at least one, and the journals that had none but
/// are listed now, with the state they were found in. No journal is in both.
/// A journal with no mark has no position, so it was not read, and the call has
/// no span in it (ADR-61).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalSpans {
    marked: BTreeMap<JournalId, MarkedOutcome>,
    unmarked: BTreeMap<JournalId, NowState>,
}

/// Why a journal gave the call no span, as it is counted: the part of the
/// outcomes it is in, with that part's own reason (ADR-72, REQ-31).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unread {
    /// A journal that had a position, and from which nothing was read as added.
    Kept(NotRead),
    /// A journal whose mark kept no position.
    NoPosition(NoPositionAtMark),
    /// A journal that had no mark.
    Unmarked(NowState),
}

impl Unread {
    /// Every reason, in the order of the parts and of each part's own: what an
    /// output that writes a count for each reason, 0 included, goes through.
    pub const ALL: [Unread; 10] = [
        Unread::Kept(NotRead::Lost(Lost::TooShort)),
        Unread::Kept(NotRead::Lost(Lost::EntryDiffers)),
        Unread::Kept(NotRead::WorktreeGone),
        Unread::Kept(NotRead::OffNow),
        Unread::Kept(NotRead::Unreadable),
        Unread::NoPosition(NoPositionAtMark::Off),
        Unread::NoPosition(NoPositionAtMark::NoEntries),
        Unread::NoPosition(NoPositionAtMark::Unreadable),
        Unread::Unmarked(NowState::On),
        Unread::Unmarked(NowState::Unreadable),
    ];
}

/// What one journal said at the hook after a call, for what it gives the call:
/// its position held and it was read (entries added or none), or nothing was
/// read, for this reason (ADR-72, REQ-31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalReading {
    /// The position held; the journal was read, and it may have no entry added.
    Read,
    /// Nothing was read as added, for this reason: the call has no span.
    Unread(Unread),
}

/// One entry read as added, with the journal and the place it is at: the three
/// that name one entry (ADR-68). Made only by [`JournalSpans::added`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedEntry {
    journal: JournalId,
    place: JournalPlace,
    entry: JournalEntry,
}

impl PlacedEntry {
    /// The journal the entry was added to.
    pub fn journal(&self) -> &JournalId {
        &self.journal
    }

    /// The place of the entry in its journal.
    pub fn place(&self) -> JournalPlace {
        self.place
    }

    /// The entry.
    pub fn entry(&self) -> &JournalEntry {
        &self.entry
    }
}

/// What one journal that had a mark said: the entries added from the position,
/// or why nothing was read.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
enum Said<'a> {
    Added {
        at: JournalPlace,
        entries: &'a [JournalEntry],
    },
    Unread(Unread),
}

/// The one match on what a marked journal said (`MarkedOutcome`, `KeptOutcome`):
/// `JournalSpans::added`, `JournalSpans::readings` and the check of
/// `JournalSpans::restore` are made from it. No arm is a catch-all, so a new
/// outcome fails to compile here.
fn said(outcome: &MarkedOutcome) -> Said<'_> {
    match outcome {
        MarkedOutcome::Kept {
            at,
            outcome: KeptOutcome::Added(entries),
        } => Said::Added { at: *at, entries },
        MarkedOutcome::Kept {
            outcome: KeptOutcome::NotRead(why),
            ..
        } => Said::Unread(Unread::Kept(*why)),
        MarkedOutcome::NoPosition(why) => Said::Unread(Unread::NoPosition(*why)),
    }
}

impl JournalSpans {
    /// The outcomes as a store kept them. Only the mapper that restores a kept
    /// fact calls it; a new outcome is made by [`HeadMarks::since`] alone.
    /// There is at least one marked journal by the type of the argument.
    ///
    /// # Errors
    ///
    /// - [`JournalSpansError::Duplicate`]: one journal given twice, in one part or
    ///   in both.
    /// - [`JournalSpansError::PlaceOverflow`]: a journal's entries added would lie
    ///   past the largest place a place holds, which [`HeadMarks::since`] never
    ///   makes.
    pub fn restore(
        marked: NonEmpty<(JournalId, MarkedOutcome)>,
        unmarked: Vec<(JournalId, NowState)>,
    ) -> Result<JournalSpans, JournalSpansError> {
        let marked = match by_journal(marked.as_slice().iter().cloned()) {
            Ok(marked) => marked,
            Err(journal) => return Err(JournalSpansError::Duplicate(journal)),
        };
        let unmarked = match by_journal(unmarked) {
            Ok(unmarked) => unmarked,
            Err(journal) => return Err(JournalSpansError::Duplicate(journal)),
        };
        for journal in unmarked.keys() {
            if marked.contains_key(journal) {
                return Err(JournalSpansError::Duplicate(*journal));
            }
        }
        for (journal, outcome) in &marked {
            if let Said::Added { at, entries } = said(outcome)
                && last_place(at, entries.len()).is_none()
            {
                return Err(JournalSpansError::PlaceOverflow(*journal));
            }
        }
        Ok(JournalSpans { marked, unmarked })
    }

    /// The journals that had a mark; never empty.
    pub fn marked(&self) -> &BTreeMap<JournalId, MarkedOutcome> {
        &self.marked
    }

    /// The journals that had no mark, with the state found now.
    pub fn unmarked(&self) -> &BTreeMap<JournalId, NowState> {
        &self.unmarked
    }

    /// The entries read as added, each with its place, journal by journal in the
    /// order of the identifiers and, within one, oldest first. Only a journal
    /// whose position held has any (ADR-61, ADR-68). The place of the entry at
    /// index `i` is `at.after(i)`.
    ///
    /// It relies on `last_place` having given `Some` for every `Added` outcome,
    /// which [`HeadMarks::since`] and [`JournalSpans::restore`] make sure of, so
    /// every entry gets its place.
    pub fn added(&self) -> Vec<PlacedEntry> {
        let mut placed = Vec::new();
        for (journal, marked) in &self.marked {
            let (at, entries) = match said(marked) {
                Said::Added { at, entries } => (at, entries),
                Said::Unread(_) => continue,
            };
            let places = std::iter::successors(at.after(0), |place| place.after(0));
            for (place, entry) in places.zip(entries) {
                placed.push(PlacedEntry {
                    journal: *journal,
                    place,
                    entry: entry.clone(),
                });
            }
        }
        placed
    }

    /// What each journal said for the call: marked journals first and then
    /// unmarked ones, each in the order of the identifiers. A marked journal is
    /// said by the one private function that tells what it gives the call
    /// (`said`), an unmarked one is [`Unread::Unmarked`] with the state found.
    ///
    /// The module counts nothing; the counts are worked out over the sightings,
    /// in the module of links.
    pub fn readings(&self) -> Vec<(JournalId, JournalReading)> {
        let marked = self.marked.iter().map(|(journal, outcome)| {
            let reading = match said(outcome) {
                Said::Added { .. } => JournalReading::Read,
                Said::Unread(why) => JournalReading::Unread(why),
            };
            (*journal, reading)
        });
        let unmarked = self
            .unmarked
            .iter()
            .map(|(journal, state)| (*journal, JournalReading::Unread(Unread::Unmarked(*state))));
        marked.chain(unmarked).collect()
    }
}

/// Why a set of outcomes cannot be put back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum JournalSpansError {
    /// One journal has two outcomes: given twice in one part, or in both.
    #[error("a journal has two outcomes")]
    Duplicate(JournalId),
    /// A journal's entries added would be at places past the largest a place
    /// holds; [`HeadMarks::since`] makes no such value.
    #[error("a journal's entries added are past the largest place")]
    PlaceOverflow(JournalId),
}

/// The items by journal, or the first journal that comes twice.
fn by_journal<T>(
    items: impl IntoIterator<Item = (JournalId, T)>,
) -> Result<BTreeMap<JournalId, T>, JournalId> {
    let mut found = BTreeMap::new();
    for (journal, item) in items {
        if found.insert(journal, item).is_some() {
            return Err(journal);
        }
    }
    Ok(found)
}

/// What a journal with a position says of what was read from it: the one place
/// the answer of the edge and the position that asked meet.
fn judge(position: &Position, tail: Tail) -> KeptOutcome {
    match tail {
        Tail::WorktreeGone => KeptOutcome::NotRead(NotRead::WorktreeGone),
        Tail::Off => KeptOutcome::NotRead(NotRead::OffNow),
        Tail::Unreadable => KeptOutcome::NotRead(NotRead::Unreadable),
        Tail::Entries(entries) => judge_entries(position, entries),
    }
}

/// The place of the newest entry read from a position at `at` with `added`
/// entries after it: `at` when none was added, else `at.after(added - 1)`.
/// `None` when that place would be past the largest a place holds.
///
/// The one statement of when the entries added fit the journal's count; the place
/// itself is [`JournalPlace::after`]'s.
fn last_place(at: JournalPlace, added: usize) -> Option<JournalPlace> {
    if added == 0 {
        return Some(at);
    }
    u64::try_from(added - 1)
        .ok()
        .and_then(|index| at.after(index))
}

/// The entries read from the position kept: lost when there is none or the
/// first is not the entry kept, unreadable when the entries after the first lie
/// past the largest place a place holds, else the entries after the first.
fn judge_entries(position: &Position, entries: Vec<JournalEntry>) -> KeptOutcome {
    let mut entries = entries.into_iter();
    let Some(first) = entries.next() else {
        return KeptOutcome::NotRead(NotRead::Lost(Lost::TooShort));
    };
    if first != position.newest {
        return KeptOutcome::NotRead(NotRead::Lost(Lost::EntryDiffers));
    }
    let added: Vec<JournalEntry> = entries.collect();
    if last_place(position.newest_at, added.len()).is_none() {
        return KeptOutcome::NotRead(NotRead::Unreadable);
    }
    KeptOutcome::Added(added)
}

/// Builders of placed entries for tests in this crate: a [`PlacedEntry`] is made
/// by [`JournalSpans::added`] alone, and a test of a rule that takes one needs
/// one without a journal to read it from.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    /// The entry `entry` of `journal`, at `place`.
    pub(crate) fn placed(
        journal: JournalId,
        place: JournalPlace,
        entry: JournalEntry,
    ) -> PlacedEntry {
        PlacedEntry {
            journal,
            place,
            entry,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::placed as placed_entry;
    use super::*;
    use crate::domain::commit::fixtures::{amended, checked_out, made};

    fn journal(byte: u8) -> JournalId {
        JournalId::from_sha256(&[byte; 32])
    }

    fn place(n: u64) -> JournalPlace {
        JournalPlace::new(NonZeroU64::new(n).expect("a place is 1 or more"))
    }

    fn at(n: u64, entry: JournalEntry) -> Position {
        Position::new(place(n), entry)
    }

    fn marks(list: Vec<(JournalId, JournalMark)>) -> HeadMarks {
        let list = NonEmpty::new(list).expect("at least one mark");
        HeadMarks::new(list).expect("each journal once")
    }

    fn now(list: Vec<(JournalId, NowState)>) -> JournalsNow {
        JournalsNow::new(list).expect("each journal once")
    }

    fn off() -> JournalMark {
        JournalMark::NoPosition(NoPositionAtMark::Off)
    }

    fn empty() -> JournalMark {
        JournalMark::NoPosition(NoPositionAtMark::NoEntries)
    }

    fn blind() -> JournalMark {
        JournalMark::NoPosition(NoPositionAtMark::Unreadable)
    }

    fn kept(n: u64, newest: &JournalEntry) -> JournalMark {
        JournalMark::Kept(at(n, newest.clone()))
    }

    fn kept_outcome(n: u64, outcome: KeptOutcome) -> MarkedOutcome {
        MarkedOutcome::Kept {
            at: place(n),
            outcome,
        }
    }

    #[test]
    fn marks_were_taken_here_when_they_hold_the_lasting_journal_whatever_the_others() {
        let newest = made(Some(1), 2);
        let cases = [
            (
                "the lasting journal only",
                marks(vec![(journal(1), off())]),
                MarkOrigin::Here,
            ),
            (
                "the lasting journal and others",
                marks(vec![
                    (journal(1), kept(3, &newest)),
                    (journal(2), off()),
                    (journal(3), blind()),
                ]),
                MarkOrigin::Here,
            ),
            (
                "the lasting journal, with no position kept for it",
                marks(vec![(journal(1), blind()), (journal(2), kept(3, &newest))]),
                MarkOrigin::Here,
            ),
            (
                "other journals, none of them the lasting one",
                marks(vec![(journal(2), kept(3, &newest)), (journal(3), empty())]),
                MarkOrigin::Elsewhere,
            ),
            (
                "one other journal",
                marks(vec![(journal(9), off())]),
                MarkOrigin::Elsewhere,
            ),
        ];
        assert_eq!(cases.len(), 5);
        for (name, held, expected) in cases {
            assert_eq!(held.taken_in(&journal(1)), expected, "{name}");
        }
    }

    /// Runs the rule, answering each question from `answers`, and returns what it
    /// said with the questions it asked, in order. A question with no answer is
    /// answered as unreadable.
    fn run(
        marks: &HeadMarks,
        now: &JournalsNow,
        answers: &BTreeMap<JournalId, Tail>,
    ) -> (JournalSpans, Vec<(JournalId, JournalPlace)>) {
        let mut asked = Vec::new();
        let spans = marks.since(now, |question| {
            asked.push((*question.journal(), question.read_from()));
            answers
                .get(question.journal())
                .cloned()
                .unwrap_or(Tail::Unreadable)
        });
        (spans, asked)
    }

    type MarkedList = Vec<(JournalId, MarkedOutcome)>;
    type UnmarkedList = Vec<(JournalId, NowState)>;

    /// What the spans hold, as a store would hand it back.
    fn parts(spans: &JournalSpans) -> (MarkedList, UnmarkedList) {
        let marked = spans
            .marked()
            .iter()
            .map(|(journal, outcome)| (*journal, outcome.clone()))
            .collect();
        let unmarked = spans
            .unmarked()
            .iter()
            .map(|(journal, state)| (*journal, *state))
            .collect();
        (marked, unmarked)
    }

    /// The spans put back through `restore` from what they hold.
    fn restored(spans: &JournalSpans) -> JournalSpans {
        let (marked, unmarked) = parts(spans);
        let marked = NonEmpty::new(marked).expect("at least one marked journal");
        JournalSpans::restore(marked, unmarked).expect("what was made is whole")
    }

    /// What one journal says in a case: in the marked part, or in the other.
    #[derive(Debug, PartialEq)]
    enum Says {
        Marked(MarkedOutcome),
        Unmarked(NowState),
    }

    /// One case of the table of one journal: its mark (none: a journal with no
    /// mark, beside another that has one), whether `JournalsNow` lists it and
    /// how, what the reader answers, what is said and where it was read from.
    struct Case {
        mark: Option<JournalMark>,
        listed: Option<NowState>,
        tail: Option<Tail>,
        says: Says,
        asked: Option<JournalPlace>,
    }

    const WHY: [NoPositionAtMark; 3] = [
        NoPositionAtMark::Off,
        NoPositionAtMark::NoEntries,
        NoPositionAtMark::Unreadable,
    ];

    const LISTED: [Option<NowState>; 3] = [Some(NowState::On), Some(NowState::Unreadable), None];

    /// Every case the rule can be given for one journal: each state of the mark,
    /// each answer of the reader where there is a position, and each way
    /// `JournalsNow` lists the journal, except a journal with no mark that is not
    /// listed at all (it appears nowhere).
    fn rule_cases() -> Vec<Case> {
        let newest = made(Some(1), 2);
        let rest = vec![made(Some(2), 3), made(Some(3), 4)];
        let mut with_rest = vec![newest.clone()];
        with_rest.extend(rest.clone());
        let not_read = KeptOutcome::NotRead;
        let too_short = not_read(NotRead::Lost(Lost::TooShort));
        let differs = not_read(NotRead::Lost(Lost::EntryDiffers));
        let added_none = KeptOutcome::Added(vec![]);
        let kept_rows = vec![
            (Tail::WorktreeGone, not_read(NotRead::WorktreeGone)),
            (Tail::Off, not_read(NotRead::OffNow)),
            (Tail::Unreadable, not_read(NotRead::Unreadable)),
            (Tail::Entries(vec![]), too_short),
            (Tail::Entries(vec![amended(1, 2)]), differs),
            (Tail::Entries(vec![newest.clone()]), added_none),
            (Tail::Entries(with_rest), KeptOutcome::Added(rest)),
        ];

        let mut cases = Vec::new();
        for listed in LISTED {
            for why in WHY {
                cases.push(Case {
                    mark: Some(JournalMark::NoPosition(why)),
                    listed,
                    tail: None,
                    says: Says::Marked(MarkedOutcome::NoPosition(why)),
                    asked: None,
                });
            }
            for (tail, outcome) in &kept_rows {
                let says = MarkedOutcome::Kept {
                    at: place(3),
                    outcome: outcome.clone(),
                };
                cases.push(Case {
                    mark: Some(kept(3, &newest)),
                    listed,
                    tail: Some(tail.clone()),
                    says: Says::Marked(says),
                    asked: Some(place(3)),
                });
            }
        }
        for state in [NowState::On, NowState::Unreadable] {
            cases.push(Case {
                mark: None,
                listed: Some(state),
                tail: None,
                says: Says::Unmarked(state),
                asked: None,
            });
        }
        cases
    }

    #[test]
    fn one_journal_says_what_its_mark_its_listing_and_its_reading_say() {
        let cases = rule_cases();
        assert_eq!(cases.len(), 32);
        let target = journal(1);
        let filler = off();
        for (index, case) in cases.into_iter().enumerate() {
            // A journal with no mark stands beside another that has one: the
            // marks are never empty.
            let (marked_id, mark) = match case.mark.clone() {
                Some(mark) => (target, mark),
                None => (journal(2), filler.clone()),
            };
            let head = marks(vec![(marked_id, mark)]);
            let listed = match case.listed {
                Some(state) => vec![(target, state)],
                None => vec![],
            };
            let mut answers = BTreeMap::new();
            if let Some(tail) = &case.tail {
                answers.insert(target, tail.clone());
            }
            let (spans, asked) = run(&head, &now(listed), &answers);

            let expected_asked = match case.asked {
                Some(from) => vec![(target, from)],
                None => vec![],
            };
            assert_eq!(asked, expected_asked, "case {index}: reads");

            let marked = spans.marked();
            let unmarked = spans.unmarked();
            match &case.says {
                Says::Marked(outcome) => {
                    assert_eq!(marked.get(&target), Some(outcome), "case {index}");
                    assert_eq!(unmarked.get(&target), None, "case {index}");
                }
                Says::Unmarked(state) => {
                    assert_eq!(unmarked.get(&target), Some(state), "case {index}");
                    assert_eq!(marked.get(&target), None, "case {index}");
                }
            }
            assert_eq!(restored(&spans), spans, "case {index}: put back");
        }
    }

    #[test]
    fn every_journal_is_said_in_its_own_part() {
        let newest = made(Some(1), 2);
        let added = made(Some(2), 3);
        let head = marks(vec![
            (journal(1), kept(2, &newest)),
            (journal(2), off()),
            (journal(3), empty()),
            (journal(4), blind()),
            (journal(5), kept(4, &newest)),
            (journal(6), kept(6, &newest)),
            (journal(7), kept(7, &newest)),
        ]);
        let listed = now(vec![
            (journal(8), NowState::On),
            (journal(9), NowState::Unreadable),
        ]);
        let readable = Tail::Entries(vec![newest.clone(), added.clone()]);
        let mut answers = BTreeMap::new();
        answers.insert(journal(1), readable);
        answers.insert(journal(5), Tail::WorktreeGone);
        answers.insert(journal(6), Tail::Off);
        answers.insert(journal(7), Tail::Unreadable);
        let (spans, asked) = run(&head, &listed, &answers);

        let one_added = kept_outcome(2, KeptOutcome::Added(vec![added]));
        let gone = kept_outcome(4, KeptOutcome::NotRead(NotRead::WorktreeGone));
        let off_now = kept_outcome(6, KeptOutcome::NotRead(NotRead::OffNow));
        let unread = kept_outcome(7, KeptOutcome::NotRead(NotRead::Unreadable));
        let no_position = MarkedOutcome::NoPosition(NoPositionAtMark::Off);
        let no_entries = MarkedOutcome::NoPosition(NoPositionAtMark::NoEntries);
        let no_read = MarkedOutcome::NoPosition(NoPositionAtMark::Unreadable);
        let expected = vec![
            (journal(1), one_added),
            (journal(2), no_position),
            (journal(3), no_entries),
            (journal(4), no_read),
            (journal(5), gone),
            (journal(6), off_now),
            (journal(7), unread),
        ];
        let marked = spans.marked();
        assert_eq!(marked.len(), expected.len());
        for (id, outcome) in &expected {
            assert_eq!(marked.get(id), Some(outcome));
        }
        let unmarked = spans.unmarked();
        assert_eq!(unmarked.len(), 2);
        assert_eq!(unmarked.get(&journal(8)), Some(&NowState::On));
        assert_eq!(unmarked.get(&journal(9)), Some(&NowState::Unreadable));
        assert_eq!(asked.len(), 4);
        assert_eq!(restored(&spans), spans);
    }

    #[test]
    fn a_journal_with_a_position_is_read_when_nothing_is_listed_now() {
        let newest = made(Some(1), 2);
        let head = marks(vec![
            (journal(1), kept(2, &newest)),
            (journal(2), kept(5, &newest)),
        ]);
        let (spans, asked) = run(&head, &now(vec![]), &BTreeMap::new());
        let expected = [(journal(1), place(2)), (journal(2), place(5))];
        assert_eq!(asked, expected);
        assert_eq!(spans.marked().len(), 2);
        assert!(spans.unmarked().is_empty());
    }

    #[test]
    fn journals_are_read_in_order_each_from_its_own_position() {
        let newest = made(Some(1), 2);
        let head = marks(vec![
            (journal(2), kept(5, &newest)),
            (journal(1), kept(3, &newest)),
        ]);
        let (_, asked) = run(&head, &now(vec![]), &BTreeMap::new());
        let expected = [(journal(1), place(3)), (journal(2), place(5))];
        assert_eq!(asked, expected);
    }

    #[test]
    fn a_journal_that_cannot_be_read_does_not_stop_the_others() {
        let newest = made(Some(1), 2);
        let head = marks(vec![
            (journal(1), kept(2, &newest)),
            (journal(2), kept(3, &newest)),
        ]);
        let mut answers = BTreeMap::new();
        answers.insert(journal(1), Tail::Unreadable);
        answers.insert(journal(2), Tail::Entries(vec![newest.clone()]));
        let (spans, asked) = run(&head, &now(vec![]), &answers);
        assert_eq!(asked.len(), 2);
        let marked = spans.marked();
        let unread = kept_outcome(2, KeptOutcome::NotRead(NotRead::Unreadable));
        let nothing = kept_outcome(3, KeptOutcome::Added(vec![]));
        assert_eq!(marked.get(&journal(1)), Some(&unread));
        assert_eq!(marked.get(&journal(2)), Some(&nothing));

        // Every mark could not be judged: each journal still says so, and none
        // is read.
        let head = marks(vec![(journal(1), blind()), (journal(2), blind())]);
        let (spans, asked) = run(&head, &now(vec![]), &BTreeMap::new());
        assert!(asked.is_empty());
        let no_read = MarkedOutcome::NoPosition(NoPositionAtMark::Unreadable);
        assert_eq!(spans.marked().len(), 2);
        assert_eq!(spans.marked().get(&journal(1)), Some(&no_read));
        assert_eq!(spans.marked().get(&journal(2)), Some(&no_read));
    }

    #[test]
    fn a_marked_journal_listed_now_is_not_in_the_unmarked_part() {
        let newest = made(Some(1), 2);
        let marks_given = [off(), empty(), blind(), kept(2, &newest)];
        for (index, mark) in marks_given.into_iter().enumerate() {
            for state in [NowState::On, NowState::Unreadable] {
                let head = marks(vec![(journal(1), mark.clone())]);
                let listed = now(vec![(journal(1), state)]);
                let mut answers = BTreeMap::new();
                answers.insert(journal(1), Tail::Entries(vec![newest.clone()]));
                let (spans, _) = run(&head, &listed, &answers);
                assert!(spans.unmarked().is_empty(), "mark {index}, {state:?}");
                assert!(spans.marked().contains_key(&journal(1)), "mark {index}");
            }
        }
    }

    #[test]
    fn a_journal_given_twice_is_refused() {
        let list = vec![
            (journal(1), off()),
            (journal(2), empty()),
            (journal(1), blind()),
        ];
        let list = NonEmpty::new(list).expect("three marks");
        let expected = Err(HeadMarksError::Duplicate(journal(1)));
        assert_eq!(HeadMarks::new(list), expected);

        let states = [NowState::On, NowState::Unreadable];
        for first in states {
            for second in states {
                let list = vec![(journal(1), first), (journal(1), second)];
                let expected = Err(JournalsNowError::Duplicate(journal(1)));
                assert_eq!(JournalsNow::new(list), expected);
            }
        }
        let none = JournalsNow::new(vec![]).expect("none listed is an answer");
        assert!(none.journals().is_empty());
    }

    /// One row of the table of what `restore` takes: the parts given, and the
    /// journal that comes twice when it is refused.
    struct Row {
        marked: Vec<(JournalId, MarkedOutcome)>,
        unmarked: Vec<(JournalId, NowState)>,
        refused: Option<JournalId>,
    }

    #[test]
    fn restore_refuses_what_the_rule_cannot_make() {
        let off_outcome = MarkedOutcome::NoPosition(NoPositionAtMark::Off);
        let blind_outcome = MarkedOutcome::NoPosition(NoPositionAtMark::Unreadable);

        // What the rule made for a small set of journals, taken apart.
        let newest = made(Some(1), 2);
        let head = marks(vec![(journal(1), kept(2, &newest)), (journal(2), off())]);
        let mut answers = BTreeMap::new();
        answers.insert(journal(1), Tail::Entries(vec![newest.clone()]));
        let listed = now(vec![(journal(3), NowState::On)]);
        let (made, _) = run(&head, &listed, &answers);
        let (made_marked, made_unmarked) = parts(&made);

        let rows = vec![
            Row {
                marked: vec![
                    (journal(1), off_outcome.clone()),
                    (journal(1), blind_outcome.clone()),
                ],
                unmarked: vec![],
                refused: Some(journal(1)),
            },
            Row {
                marked: vec![(journal(1), off_outcome.clone())],
                unmarked: vec![(journal(2), NowState::On), (journal(2), NowState::On)],
                refused: Some(journal(2)),
            },
            Row {
                marked: vec![(journal(1), off_outcome)],
                unmarked: vec![(journal(1), NowState::On)],
                refused: Some(journal(1)),
            },
            Row {
                marked: vec![(journal(1), blind_outcome)],
                unmarked: vec![],
                refused: None,
            },
            Row {
                marked: made_marked,
                unmarked: made_unmarked,
                refused: None,
            },
        ];
        assert_eq!(rows.len(), 5);
        for (index, row) in rows.into_iter().enumerate() {
            let given = NonEmpty::new(row.marked.clone()).expect("a marked journal");
            let got = JournalSpans::restore(given, row.unmarked.clone());
            match row.refused {
                Some(twice) => {
                    let expected = Err(JournalSpansError::Duplicate(twice));
                    assert_eq!(got, expected, "row {index}");
                }
                None => {
                    let spans = got.unwrap_or_else(|error| panic!("row {index}: {error}"));
                    let marked: BTreeMap<_, _> = row.marked.iter().cloned().collect();
                    let unmarked: BTreeMap<_, _> = row.unmarked.iter().cloned().collect();
                    assert_eq!(spans.marked(), &marked, "row {index}");
                    assert_eq!(spans.unmarked(), &unmarked, "row {index}");
                }
            }
        }
        assert_eq!(restored(&made), made);
    }

    /// One reading that starts one entry off the position kept.
    struct OffByOne {
        name: &'static str,
        at: u64,
        newest: JournalEntry,
        read: Vec<JournalEntry>,
        expected: MarkedOutcome,
    }

    #[test]
    fn a_reading_one_entry_off_is_a_lost_position_except_where_nothing_can_tell() {
        let differs = KeptOutcome::NotRead(NotRead::Lost(Lost::EntryDiffers));
        let lost = |n: u64| kept_outcome(n, differs.clone());
        let two_kept = KeptOutcome::Added(vec![made(Some(2), 2), made(Some(2), 3)]);
        let one_kept = KeptOutcome::Added(vec![made(Some(2), 3)]);
        let after_expiry = KeptOutcome::Added(vec![made(Some(1), 2)]);
        let rows = vec![
            OffByOne {
                name: "early: the first entry differs",
                at: 3,
                newest: made(Some(1), 2),
                read: vec![made(Some(0), 1), made(Some(1), 2), made(Some(2), 3)],
                expected: lost(3),
            },
            OffByOne {
                name: "late, after an entry that moved HEAD to where it was",
                at: 2,
                newest: made(Some(1), 2),
                read: vec![made(Some(2), 2), made(Some(2), 3)],
                expected: lost(2),
            },
            OffByOne {
                name: "early, the entry kept is one that moved HEAD to where it was",
                at: 3,
                newest: made(Some(2), 2),
                read: vec![made(Some(1), 2), made(Some(2), 2), made(Some(2), 3)],
                expected: lost(3),
            },
            OffByOne {
                name: "the same place, an amend or not",
                at: 2,
                newest: made(Some(1), 2),
                read: vec![amended(1, 2)],
                expected: lost(2),
            },
            // The comparison of a position looks at whether the entry only moved
            // HEAD too (ADR-70).
            OffByOne {
                name: "the same place, moved or not",
                at: 2,
                newest: made(Some(2), 2),
                read: vec![checked_out(Some(2), 2)],
                expected: lost(2),
            },
            // The limit of the module doc: two equal entries next to each other,
            // read one entry early. The entry kept is counted as added. If this
            // changes, the Limits of the module doc change with it.
            OffByOne {
                name: "limit: equal entries next to each other, early",
                at: 4,
                newest: made(Some(2), 2),
                read: vec![made(Some(2), 2), made(Some(2), 2), made(Some(2), 3)],
                expected: kept_outcome(4, two_kept),
            },
            // The limit of the module doc: the same, read one entry late. One
            // equal entry is left out. If this changes, the Limits of the module
            // doc change with it.
            OffByOne {
                name: "limit: equal entries next to each other, late",
                at: 3,
                newest: made(Some(2), 2),
                read: vec![made(Some(2), 2), made(Some(2), 3)],
                expected: kept_outcome(3, one_kept),
            },
            // The limit of the module doc: older entries expired during the call
            // (the first of `1: 0 -> 1`, `2: 1 -> 1`, `3: 1 -> 1`, `4: 1 -> 2`),
            // so an equal entry came to the place kept and the one before it is
            // left out. If this changes, the Limits of the module doc change with
            // it.
            OffByOne {
                name: "limit: older entries expired, an equal entry at the place",
                at: 2,
                newest: made(Some(1), 1),
                read: vec![made(Some(1), 1), made(Some(1), 2)],
                expected: kept_outcome(2, after_expiry),
            },
        ];
        assert_eq!(rows.len(), 8);
        for row in rows {
            let name = row.name;
            let head = marks(vec![(journal(1), kept(row.at, &row.newest))]);
            let mut answers = BTreeMap::new();
            answers.insert(journal(1), Tail::Entries(row.read));
            let (spans, _) = run(&head, &now(vec![]), &answers);
            let marked = spans.marked();
            assert_eq!(marked.get(&journal(1)), Some(&row.expected), "{name}");
        }
    }

    #[test]
    fn a_place_after_another_is_counted_from_it_and_never_wraps() {
        let cases = [
            (3, 0, Some(4)),
            (3, 2, Some(6)),
            (1, 0, Some(2)),
            (u64::MAX, 0, None),
            (u64::MAX - 1, 0, Some(u64::MAX)),
            (2, u64::MAX, None),
        ];
        assert_eq!(cases.len(), 6);
        for (from, index, expected) in cases {
            let got = place(from).after(index).map(|after| after.get().get());
            assert_eq!(got, expected, "{from} after {index}");
        }
    }

    /// One row of the table of what `added` returns: the mark of the journal
    /// (none: a journal with no mark, beside another that has one), how
    /// `JournalsNow` lists it, what the reader answers, and the entries read as
    /// added.
    struct AddedRow {
        name: &'static str,
        mark: Option<JournalMark>,
        listed: Option<NowState>,
        tail: Option<Tail>,
        expected: Vec<PlacedEntry>,
    }

    fn placed(journal: JournalId, at: u64, entry: &JournalEntry) -> PlacedEntry {
        placed_entry(journal, place(at), entry.clone())
    }

    #[test]
    fn only_a_journal_whose_position_held_has_entries_read_as_added() {
        let target = journal(1);
        let newest = made(Some(1), 2);
        let added = made(Some(2), 3);
        let rows = vec![
            AddedRow {
                name: "kept, the position held, one entry added",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Entries(vec![newest.clone(), added.clone()])),
                expected: vec![placed(target, 4, &added)],
            },
            AddedRow {
                name: "kept, lost: too short",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Entries(vec![])),
                expected: vec![],
            },
            AddedRow {
                name: "kept, lost: the entry differs",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Entries(vec![amended(1, 2), added.clone()])),
                expected: vec![],
            },
            AddedRow {
                name: "kept, the worktree is gone",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::WorktreeGone),
                expected: vec![],
            },
            AddedRow {
                name: "kept, off now",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Off),
                expected: vec![],
            },
            AddedRow {
                name: "kept, unreadable",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Unreadable),
                expected: vec![],
            },
            AddedRow {
                name: "no position: off",
                mark: Some(off()),
                listed: Some(NowState::On),
                tail: None,
                expected: vec![],
            },
            AddedRow {
                name: "no position: no entries",
                mark: Some(empty()),
                listed: Some(NowState::On),
                tail: None,
                expected: vec![],
            },
            AddedRow {
                name: "no position: unreadable",
                mark: Some(blind()),
                listed: Some(NowState::On),
                tail: None,
                expected: vec![],
            },
            AddedRow {
                name: "no mark, on now",
                mark: None,
                listed: Some(NowState::On),
                tail: None,
                expected: vec![],
            },
            AddedRow {
                name: "no mark, unreadable now",
                mark: None,
                listed: Some(NowState::Unreadable),
                tail: None,
                expected: vec![],
            },
        ];
        assert_eq!(rows.len(), 11);
        for row in rows {
            let (marked_id, mark) = match row.mark {
                Some(mark) => (target, mark),
                None => (journal(2), off()),
            };
            let head = marks(vec![(marked_id, mark)]);
            let listed = match row.listed {
                Some(state) => vec![(target, state)],
                None => vec![],
            };
            let mut answers = BTreeMap::new();
            if let Some(tail) = row.tail {
                answers.insert(target, tail);
            }
            let (spans, _) = run(&head, &now(listed), &answers);
            assert_eq!(spans.added(), row.expected, "{}", row.name);
        }
    }

    #[test]
    fn entries_read_as_added_come_journal_by_journal_each_at_its_place() {
        let newest = made(Some(1), 2);
        let (a, b) = (made(Some(2), 3), made(Some(3), 4));
        let (c, d) = (made(Some(2), 5), made(Some(5), 6));
        let head = marks(vec![
            (journal(2), kept(7, &newest)),
            (journal(1), kept(3, &newest)),
        ]);
        let mut answers = BTreeMap::new();
        answers.insert(
            journal(1),
            Tail::Entries(vec![newest.clone(), a.clone(), b.clone()]),
        );
        answers.insert(
            journal(2),
            Tail::Entries(vec![newest.clone(), c.clone(), d.clone()]),
        );
        let (spans, _) = run(&head, &now(vec![]), &answers);
        let expected = vec![
            placed(journal(1), 4, &a),
            placed(journal(1), 5, &b),
            placed(journal(2), 8, &c),
            placed(journal(2), 9, &d),
        ];
        assert_eq!(spans.added(), expected);
        let first = spans.added().remove(0);
        assert_eq!(first.journal(), &journal(1));
        assert_eq!(first.place(), place(4));
        assert_eq!(first.entry(), &a);
    }

    #[test]
    fn a_reading_whose_entries_lie_past_the_largest_place_is_unreadable() {
        let newest = made(Some(1), 2);
        let head = marks(vec![(journal(1), kept(u64::MAX, &newest))]);
        let mut answers = BTreeMap::new();
        answers.insert(
            journal(1),
            Tail::Entries(vec![newest.clone(), made(Some(2), 3)]),
        );
        let (spans, _) = run(&head, &now(vec![]), &answers);
        let expected = kept_outcome(u64::MAX, KeptOutcome::NotRead(NotRead::Unreadable));
        assert_eq!(spans.marked().get(&journal(1)), Some(&expected));
        assert!(spans.added().is_empty());
    }

    #[test]
    fn a_reading_with_no_entry_added_at_the_largest_place_is_still_read() {
        let newest = made(Some(1), 2);
        let head = marks(vec![(journal(1), kept(u64::MAX, &newest))]);
        let mut answers = BTreeMap::new();
        answers.insert(journal(1), Tail::Entries(vec![newest.clone()]));
        let (spans, _) = run(&head, &now(vec![]), &answers);
        let expected = kept_outcome(u64::MAX, KeptOutcome::Added(vec![]));
        assert_eq!(spans.marked().get(&journal(1)), Some(&expected));
    }

    #[test]
    fn restore_refuses_entries_added_past_the_largest_place() {
        let outcome = kept_outcome(u64::MAX, KeptOutcome::Added(vec![made(Some(2), 3)]));
        let marked = NonEmpty::new(vec![(journal(1), outcome)]).expect("a marked journal");
        let got = JournalSpans::restore(marked, vec![]);
        assert_eq!(got, Err(JournalSpansError::PlaceOverflow(journal(1))));
    }

    #[test]
    fn the_last_place_is_where_the_newest_entry_added_is() {
        // (the place of the position, the entries added, the place of the last)
        let cases = [
            (3, 0, Some(3)),
            (3, 2, Some(5)),
            (u64::MAX, 0, Some(u64::MAX)),
            (u64::MAX - 1, 1, Some(u64::MAX)),
            (u64::MAX, 1, None),
        ];
        assert_eq!(cases.len(), 5);
        for (from, added, expected) in cases {
            let got = last_place(place(from), added).map(|last| last.get().get());
            assert_eq!(got, expected, "{added} added after {from}");
        }
    }

    #[test]
    fn entries_added_up_to_the_largest_place_are_all_given_their_places() {
        let newest = made(Some(1), 2);
        let (e1, e2) = (made(Some(2), 3), made(Some(3), 4));
        let head = marks(vec![(journal(1), kept(u64::MAX - 2, &newest))]);
        let mut answers = BTreeMap::new();
        answers.insert(
            journal(1),
            Tail::Entries(vec![newest.clone(), e1.clone(), e2.clone()]),
        );
        let (spans, _) = run(&head, &now(vec![]), &answers);
        let expected = vec![
            placed(journal(1), u64::MAX - 1, &e1),
            placed(journal(1), u64::MAX, &e2),
        ];
        assert_eq!(spans.added(), expected);
    }

    #[test]
    fn a_position_reads_back_its_place_and_its_entry() {
        let newest = made(Some(1), 2);
        let position = at(5, newest.clone());
        assert_eq!(position.newest_at(), place(5));
        assert_eq!(position.newest(), &newest);
    }

    /// One row of the table of what `readings` says of one journal: its mark
    /// (none: a journal with no mark, beside another that has one), how
    /// `JournalsNow` lists it, what the reader answers, and what it said.
    struct ReadingRow {
        name: &'static str,
        mark: Option<JournalMark>,
        listed: Option<NowState>,
        tail: Option<Tail>,
        expected: JournalReading,
    }

    #[test]
    fn each_journal_says_that_it_was_read_or_why_it_was_not() {
        let target = journal(1);
        let newest = made(Some(1), 2);
        let added = made(Some(2), 3);
        let kept_not_read = |why: NotRead| JournalReading::Unread(Unread::Kept(why));
        let no_position = |why: NoPositionAtMark| JournalReading::Unread(Unread::NoPosition(why));
        let unmarked = |state: NowState| JournalReading::Unread(Unread::Unmarked(state));
        let rows = vec![
            ReadingRow {
                name: "kept, the position held, one entry added",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Entries(vec![newest.clone(), added])),
                expected: JournalReading::Read,
            },
            ReadingRow {
                name: "kept, the position held, nothing added",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Entries(vec![newest.clone()])),
                expected: JournalReading::Read,
            },
            ReadingRow {
                name: "kept, lost: too short",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Entries(vec![])),
                expected: kept_not_read(NotRead::Lost(Lost::TooShort)),
            },
            ReadingRow {
                name: "kept, lost: the entry differs",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Entries(vec![amended(1, 2)])),
                expected: kept_not_read(NotRead::Lost(Lost::EntryDiffers)),
            },
            ReadingRow {
                name: "kept, the worktree is gone",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::WorktreeGone),
                expected: kept_not_read(NotRead::WorktreeGone),
            },
            ReadingRow {
                name: "kept, off now",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Off),
                expected: kept_not_read(NotRead::OffNow),
            },
            ReadingRow {
                name: "kept, unreadable",
                mark: Some(kept(3, &newest)),
                listed: None,
                tail: Some(Tail::Unreadable),
                expected: kept_not_read(NotRead::Unreadable),
            },
            ReadingRow {
                name: "no position: off",
                mark: Some(off()),
                listed: Some(NowState::On),
                tail: None,
                expected: no_position(NoPositionAtMark::Off),
            },
            ReadingRow {
                name: "no position: no entries",
                mark: Some(empty()),
                listed: Some(NowState::On),
                tail: None,
                expected: no_position(NoPositionAtMark::NoEntries),
            },
            ReadingRow {
                name: "no position: unreadable",
                mark: Some(blind()),
                listed: Some(NowState::On),
                tail: None,
                expected: no_position(NoPositionAtMark::Unreadable),
            },
            ReadingRow {
                name: "no mark, on now",
                mark: None,
                listed: Some(NowState::On),
                tail: None,
                expected: unmarked(NowState::On),
            },
            ReadingRow {
                name: "no mark, unreadable now",
                mark: None,
                listed: Some(NowState::Unreadable),
                tail: None,
                expected: unmarked(NowState::Unreadable),
            },
        ];
        assert_eq!(rows.len(), 12);
        for row in rows {
            let (marked_id, mark) = match row.mark {
                Some(mark) => (target, mark),
                None => (journal(2), off()),
            };
            let head = marks(vec![(marked_id, mark)]);
            let listed = match row.listed {
                Some(state) => vec![(target, state)],
                None => vec![],
            };
            let mut answers = BTreeMap::new();
            if let Some(tail) = row.tail {
                answers.insert(target, tail);
            }
            let (spans, _) = run(&head, &now(listed), &answers);
            let said_of_target: Vec<_> = spans
                .readings()
                .into_iter()
                .filter(|(id, _)| *id == target)
                .collect();
            assert_eq!(said_of_target, vec![(target, row.expected)], "{}", row.name);
        }
    }

    #[test]
    fn the_readings_come_marked_journals_first_each_in_the_order_of_the_identifiers() {
        let newest = made(Some(1), 2);
        let head = marks(vec![(journal(5), kept(3, &newest)), (journal(2), off())]);
        let listed = now(vec![
            (journal(9), NowState::Unreadable),
            (journal(1), NowState::On),
        ]);
        let mut answers = BTreeMap::new();
        answers.insert(journal(5), Tail::Entries(vec![newest.clone()]));
        let (spans, _) = run(&head, &listed, &answers);
        let expected = vec![
            (
                journal(2),
                JournalReading::Unread(Unread::NoPosition(NoPositionAtMark::Off)),
            ),
            (journal(5), JournalReading::Read),
            (
                journal(1),
                JournalReading::Unread(Unread::Unmarked(NowState::On)),
            ),
            (
                journal(9),
                JournalReading::Unread(Unread::Unmarked(NowState::Unreadable)),
            ),
        ];
        assert_eq!(spans.readings(), expected);
    }

    #[test]
    fn what_a_marked_journal_said_is_the_entries_added_or_why_none_was_read() {
        let entry = made(Some(2), 3);
        let added = kept_outcome(3, KeptOutcome::Added(vec![entry.clone()]));
        let expected = Said::Added {
            at: place(3),
            entries: &[entry],
        };
        assert_eq!(said(&added), expected);

        let kept_pair = |why: NotRead| {
            let outcome = kept_outcome(3, KeptOutcome::NotRead(why));
            (outcome, Unread::Kept(why))
        };
        let no_position_pair = |why: NoPositionAtMark| {
            let outcome = MarkedOutcome::NoPosition(why);
            (outcome, Unread::NoPosition(why))
        };
        let cases = [
            kept_pair(NotRead::Lost(Lost::TooShort)),
            kept_pair(NotRead::Lost(Lost::EntryDiffers)),
            kept_pair(NotRead::WorktreeGone),
            kept_pair(NotRead::OffNow),
            kept_pair(NotRead::Unreadable),
            no_position_pair(NoPositionAtMark::Off),
            no_position_pair(NoPositionAtMark::NoEntries),
            no_position_pair(NoPositionAtMark::Unreadable),
        ];
        assert_eq!(cases.len(), 8);
        for (index, (outcome, why)) in cases.into_iter().enumerate() {
            assert_eq!(said(&outcome), Said::Unread(why), "case {index}");
        }
    }

    #[test]
    fn a_journal_id_is_written_as_64_lowercase_hexadecimal_characters() {
        let id = journal(0xab);
        assert_eq!(id.to_hex(), "ab".repeat(32));
        assert_eq!(id.as_bytes(), &[0xab; 32]);
    }

    #[test]
    fn a_journal_id_is_read_back_from_the_text_it_is_written_as() {
        let bytes: [u8; 32] = std::array::from_fn(|index| u8::try_from(index).expect("below 32"));
        let id = JournalId::from_sha256(&bytes);
        assert_eq!(JournalId::from_hex(&id.to_hex()), Ok(id));
    }

    #[test]
    fn only_exactly_64_lowercase_hexadecimal_characters_are_a_journal_id() {
        let cases = [
            ("a capital letter", format!("{}A", "a".repeat(63))),
            ("63 characters", "a".repeat(63)),
            ("65 characters", "a".repeat(65)),
            (
                "a character that is not a digit",
                format!("{}g", "a".repeat(63)),
            ),
            ("nothing", String::new()),
        ];
        for (name, text) in cases {
            assert_eq!(
                JournalId::from_hex(&text),
                Err(JournalIdError::NotLowerHex),
                "{name}"
            );
        }
    }

    /// The place of a reason in `Unread::ALL`: an exhaustive match, so a reason
    /// that is added does not compile until it is placed here, and the test
    /// below then fails until `ALL` lists it.
    fn place_in_all(why: Unread) -> usize {
        match why {
            Unread::Kept(NotRead::Lost(Lost::TooShort)) => 0,
            Unread::Kept(NotRead::Lost(Lost::EntryDiffers)) => 1,
            Unread::Kept(NotRead::WorktreeGone) => 2,
            Unread::Kept(NotRead::OffNow) => 3,
            Unread::Kept(NotRead::Unreadable) => 4,
            Unread::NoPosition(NoPositionAtMark::Off) => 5,
            Unread::NoPosition(NoPositionAtMark::NoEntries) => 6,
            Unread::NoPosition(NoPositionAtMark::Unreadable) => 7,
            Unread::Unmarked(NowState::On) => 8,
            Unread::Unmarked(NowState::Unreadable) => 9,
        }
    }

    #[test]
    fn all_lists_every_reason_a_journal_gave_no_span_once_in_order() {
        let places: Vec<usize> = Unread::ALL.into_iter().map(place_in_all).collect();
        assert_eq!(places, (0..10).collect::<Vec<usize>>());
    }
}
