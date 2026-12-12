//! The position of each worktree's journal of HEAD kept before a tool call, and
//! what each journal says after it: the entries added since, or why there are
//! none (ADR-61, ADR-68, ADR-69).
//!
//! The module does not know git's words (the reflog, the setting that turns a
//! journal off): an edge translates them into these types. It does not decide
//! which entry makes a commit a call made, which run made it, or whether a call
//! has a span in a journal that had a position and is found gone, turned off or
//! unreadable after the call. It hands those outcomes on, apart from one
//! another and with the position, to the rule that works out links.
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
//!                                               Kept { at, Added(..) | Lost(TooShort | EntryDiffers)
//!                                                          | WorktreeGone | OffNow | Unreadable }
//!                                               NoPosition(Off | NoEntries | Unreadable)  the mark's value
//!                                             unmarked: On | Unreadable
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
//! - A journal that had no position, and a journal that had no mark, give the
//!   call no span (ADR-61).
//! - The reasons a mark kept no position are listed once, in
//!   [`NoPositionAtMark`]; the mark and the outcome hold the same value.
//!
//! What the types do not close, and the edge keeps: a reading that starts from
//! another place than the one asked, a [`Tail`] of the wrong variant, a state of
//! a journal told differently in two places, a [`JournalId`] that stands for
//! another worktree, and a [`HeadMarks`] and a [`JournalsNow`] that are of
//! another repository or of another moment: neither holds a repository or a
//! time, so it is for the edge to tell that both are of one repository, and to
//! read the journals as they are now within the hook after the call.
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
//! - A worktree that is removed and made again at one path has one
//!   [`JournalId`]; the comparison of the position usually finds it lost, and
//!   does not always.
//!
//! # Errors
//!
//! - [`HeadMarksError::Duplicate`] and [`JournalsNowError::Duplicate`]: the edge
//!   listed one worktree twice, or its way of making a [`JournalId`] gave two
//!   paths one id. Find where the id is made.
//! - [`JournalSpansError::Duplicate`]: a store holds one journal twice, or in
//!   both parts. [`HeadMarks::since`] makes no such value, so the file is
//!   damaged or the code that puts the outcomes back is wrong.
//!
//! No marks, and no marked journal among the outcomes, are not errors: the
//! argument types ([`NonEmpty`]) do not allow them.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use super::commit::JournalEntry;
use super::hex::lower_hex;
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

    /// What each journal says at the hook after the call: the one rule (ADR-61,
    /// ADR-68, ADR-69).
    ///
    /// For each journal that had a position, in the order of the identifiers,
    /// `read` is called once with where to read from, and what it answers is
    /// paired at once with that position:
    ///
    /// - `Tail::WorktreeGone`, `Tail::Off` and `Tail::Unreadable` are said as
    ///   they are.
    /// - `Tail::Entries` with no entry: the journal does not reach the position
    ///   ([`Lost::TooShort`]).
    /// - `Tail::Entries` whose first entry is not equal, as a whole, to the
    ///   entry kept: [`Lost::EntryDiffers`].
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

/// Why a set of marks cannot be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HeadMarksError {
    /// One journal is marked twice.
    #[error("a journal is marked twice")]
    Duplicate(JournalId),
}

/// What the edge found of a worktree's journal at the hook after a call, for a
/// worktree it listed. Kept as it is, in the outcome, for a journal with no mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

/// What a journal that had a position says. Whether the call has a span in the
/// journal when it is `WorktreeGone`, `OffNow` or `Unreadable` is not decided
/// here: it is for the rule that works out links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptOutcome {
    /// The position held. The entries added since, oldest first, none included;
    /// the entry at index `i` is at `at.after(i)`.
    Added(Vec<JournalEntry>),
    /// The position was lost: nothing is read as added, and the call has no span
    /// in the journal (ADR-61).
    Lost(Lost),
    /// The worktree of the journal is not there any more.
    WorktreeGone,
    /// The worktree is there and its journal is turned off now.
    OffNow,
    /// The journal could not be read. The other journals are kept as they are
    /// (ADR-64: the hook takes in what it can).
    Unreadable,
}

/// What was seen of a position that did not hold. Each is an observation, and
/// each has more than one cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

impl JournalSpans {
    /// The outcomes as a store kept them. Only the mapper that restores a kept
    /// fact calls it; a new outcome is made by [`HeadMarks::since`] alone.
    /// There is at least one marked journal by the type of the argument.
    ///
    /// # Errors
    ///
    /// [`JournalSpansError::Duplicate`]: one journal given twice, in one part or
    /// in both.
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
}

/// Why a set of outcomes cannot be put back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum JournalSpansError {
    /// One journal has two outcomes: given twice in one part, or in both.
    #[error("a journal has two outcomes")]
    Duplicate(JournalId),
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
        Tail::WorktreeGone => KeptOutcome::WorktreeGone,
        Tail::Off => KeptOutcome::OffNow,
        Tail::Unreadable => KeptOutcome::Unreadable,
        Tail::Entries(entries) => judge_entries(position, entries),
    }
}

/// The entries read from the position kept: lost when there is none or the
/// first is not the entry kept, else the entries after the first.
fn judge_entries(position: &Position, entries: Vec<JournalEntry>) -> KeptOutcome {
    let mut entries = entries.into_iter();
    let Some(first) = entries.next() else {
        return KeptOutcome::Lost(Lost::TooShort);
    };
    if first != position.newest {
        return KeptOutcome::Lost(Lost::EntryDiffers);
    }
    KeptOutcome::Added(entries.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::{amended, moved};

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
        let newest = moved(Some(1), 2);
        let rest = vec![moved(Some(2), 3), moved(Some(3), 4)];
        let mut with_rest = vec![newest.clone()];
        with_rest.extend(rest.clone());
        let too_short = KeptOutcome::Lost(Lost::TooShort);
        let differs = KeptOutcome::Lost(Lost::EntryDiffers);
        let added_none = KeptOutcome::Added(vec![]);
        let kept_rows = vec![
            (Tail::WorktreeGone, KeptOutcome::WorktreeGone),
            (Tail::Off, KeptOutcome::OffNow),
            (Tail::Unreadable, KeptOutcome::Unreadable),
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
        let newest = moved(Some(1), 2);
        let added = moved(Some(2), 3);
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
        let gone = kept_outcome(4, KeptOutcome::WorktreeGone);
        let off_now = kept_outcome(6, KeptOutcome::OffNow);
        let unread = kept_outcome(7, KeptOutcome::Unreadable);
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
        let newest = moved(Some(1), 2);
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
        let newest = moved(Some(1), 2);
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
        let newest = moved(Some(1), 2);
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
        let unread = kept_outcome(2, KeptOutcome::Unreadable);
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
        let newest = moved(Some(1), 2);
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
        let newest = moved(Some(1), 2);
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
        let lost = |n: u64| kept_outcome(n, KeptOutcome::Lost(Lost::EntryDiffers));
        let two_kept = KeptOutcome::Added(vec![moved(Some(2), 2), moved(Some(2), 3)]);
        let one_kept = KeptOutcome::Added(vec![moved(Some(2), 3)]);
        let after_expiry = KeptOutcome::Added(vec![moved(Some(1), 2)]);
        let rows = vec![
            OffByOne {
                name: "early: the first entry differs",
                at: 3,
                newest: moved(Some(1), 2),
                read: vec![moved(Some(0), 1), moved(Some(1), 2), moved(Some(2), 3)],
                expected: lost(3),
            },
            OffByOne {
                name: "late, after an entry that moved HEAD to where it was",
                at: 2,
                newest: moved(Some(1), 2),
                read: vec![moved(Some(2), 2), moved(Some(2), 3)],
                expected: lost(2),
            },
            OffByOne {
                name: "early, the entry kept is one that moved HEAD to where it was",
                at: 3,
                newest: moved(Some(2), 2),
                read: vec![moved(Some(1), 2), moved(Some(2), 2), moved(Some(2), 3)],
                expected: lost(3),
            },
            OffByOne {
                name: "the same place, an amend or not",
                at: 2,
                newest: moved(Some(1), 2),
                read: vec![amended(1, 2)],
                expected: lost(2),
            },
            // The limit of the module doc: two equal entries next to each other,
            // read one entry early. The entry kept is counted as added. If this
            // changes, the Limits of the module doc change with it.
            OffByOne {
                name: "limit: equal entries next to each other, early",
                at: 4,
                newest: moved(Some(2), 2),
                read: vec![moved(Some(2), 2), moved(Some(2), 2), moved(Some(2), 3)],
                expected: kept_outcome(4, two_kept),
            },
            // The limit of the module doc: the same, read one entry late. One
            // equal entry is left out. If this changes, the Limits of the module
            // doc change with it.
            OffByOne {
                name: "limit: equal entries next to each other, late",
                at: 3,
                newest: moved(Some(2), 2),
                read: vec![moved(Some(2), 2), moved(Some(2), 3)],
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
                newest: moved(Some(1), 1),
                read: vec![moved(Some(1), 1), moved(Some(1), 2)],
                expected: kept_outcome(2, after_expiry),
            },
        ];
        assert_eq!(rows.len(), 7);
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

    #[test]
    fn a_position_reads_back_its_place_and_its_entry() {
        let newest = moved(Some(1), 2);
        let position = at(5, newest.clone());
        assert_eq!(position.newest_at(), place(5));
        assert_eq!(position.newest(), &newest);
    }

    #[test]
    fn a_journal_id_is_written_as_64_lowercase_hexadecimal_characters() {
        let id = journal(0xab);
        assert_eq!(id.to_hex(), "ab".repeat(32));
        assert_eq!(id.as_bytes(), &[0xab; 32]);
    }
}
