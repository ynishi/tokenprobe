//! What could not be counted: the inputs the ledger could not read, and the
//! files of the ledger that were damaged (REQ-31; ADR-42, ADR-84, ADR-85).
//!
//! A figure that left out what it could not count would be wrong without
//! saying so, so every report names the part of the ledger it could not read
//! beside its figures. There are two kinds, and both are counted here and
//! never dropped:
//!
//! ```text
//! an unreadable input   something a source sent and no fact could be made of;
//!                       the ledger keeps a record of it, with the session it
//!                       belonged to when that could be told
//!                       ── UnreadableCounts: by session, and with none
//! a damaged file        a file of the ledger that cannot be read back; it costs
//!                       the fact it held, and which session that was cannot be
//!                       told
//!                       ── Damaged: each with where it is and why
//!
//! UnreadableCounts::against(range, damaged)
//!   the whole ledger  every record and every damaged file      ─> withholds a measure
//!   one session       the records of that session              ─> withholds a measure
//!                     the records with no session, and the
//!                     damaged files                            ─> reported beside it
//! ```
//!
//! Invariants:
//!
//! - A damaged file counts against the whole ledger and never against one
//!   session: what it held is not known, so it may be of any session. It is
//!   reported beside a measure of a session, without withholding it (ADR-84).
//! - An unreadable record that names a session counts against that session and
//!   the whole ledger alone; one that names none counts against the whole ledger
//!   alone and is reported beside a session (ADR-84).
//! - What decides which of these counts against a range is
//!   [`UnreadableCounts::against`], and nothing else.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::ids::SessionId;

/// Splits `items`, the links of chains each of which follows the one its
/// `after` names, into those that stand and those cut off by a file that could
/// not be read (ADR-85).
///
/// An item is cut when the key it follows is held by no item and `unread` says
/// it names a file that could not be read, and so is every item that follows a
/// cut one, however far down the chain. An item that follows a key no item
/// holds and no unread file names is left standing: whether its chain is whole
/// is for the chain to say. The standing keep the order of `items`; the cut
/// come nearest the unread file first.
pub fn cut_after_unread<T, K: Ord + Clone>(
    items: Vec<T>,
    key: impl Fn(&T) -> &K,
    after: impl Fn(&T) -> Option<&K>,
    unread: impl Fn(&K) -> bool,
) -> (Vec<T>, Vec<T>) {
    let held: BTreeSet<K> = items.iter().map(|item| key(item).clone()).collect();
    let mut cut_keys: BTreeSet<K> = BTreeSet::new();
    let mut standing = items;
    let mut cut = Vec::new();
    loop {
        let (now_cut, rest): (Vec<T>, Vec<T>) = standing.into_iter().partition(|item| {
            after(item).is_some_and(|followed| {
                cut_keys.contains(followed) || (!held.contains(followed) && unread(followed))
            })
        });
        standing = rest;
        if now_cut.is_empty() {
            break;
        }
        cut_keys.extend(now_cut.iter().map(|item| key(item).clone()));
        cut.extend(now_cut);
    }
    (standing, cut)
}

/// A file of the ledger that could not be read back, with where it is and why.
///
/// It is made by the store that found it, and it holds no content of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedFile {
    location: String,
    reason: String,
}

impl DamagedFile {
    /// A file at `location`, relative to the ledger, that cannot be read for
    /// `reason`.
    pub fn new(location: String, reason: String) -> Self {
        Self { location, reason }
    }

    /// Where the file is, relative to the directory of the ledger.
    pub fn location(&self) -> &str {
        &self.location
    }

    /// Why it cannot be read.
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// The damaged files of a read, in the order they were met.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Damaged {
    files: Vec<DamagedFile>,
}

impl Damaged {
    /// Adds a file that was met.
    pub fn push(&mut self, file: DamagedFile) {
        self.files.push(file);
    }

    /// Adds the files of `other`, after these.
    pub fn absorb(&mut self, other: Damaged) {
        self.files.extend(other.files);
    }

    /// How many files are damaged.
    pub fn count(&self) -> u64 {
        u64::try_from(self.files.len()).unwrap_or(u64::MAX)
    }

    /// Whether no file is damaged.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The files, in the order they were met.
    pub fn files(&self) -> &[DamagedFile] {
        &self.files
    }
}

/// How many records of unreadable inputs the ledger holds, by the session each
/// belongs to, and how many belong to none that can be told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnreadableCounts {
    by_session: BTreeMap<SessionId, u64>,
    unknown: u64,
}

impl UnreadableCounts {
    /// Counts one record of the input of `session`, or of none that can be told.
    pub fn add(&mut self, session: Option<&SessionId>) {
        match session {
            Some(session) => {
                let count = self.by_session.entry(session.clone()).or_insert(0);
                *count = count.saturating_add(1);
            }
            None => self.unknown = self.unknown.saturating_add(1),
        }
    }

    /// Every record, whatever its session.
    pub fn total(&self) -> u64 {
        self.by_session
            .values()
            .fold(self.unknown, |sum, count| sum.saturating_add(*count))
    }

    /// The records of `session`.
    pub fn of_session(&self, session: &SessionId) -> u64 {
        self.by_session.get(session).copied().unwrap_or(0)
    }

    /// The records of no session that can be told.
    pub fn unknown(&self) -> u64 {
        self.unknown
    }

    /// The records of each session that has any, in the order of the sessions.
    pub fn sessions(&self) -> impl Iterator<Item = (&SessionId, u64)> {
        self.by_session
            .iter()
            .map(|(session, count)| (session, *count))
    }

    /// What counts against a range, and what is reported beside it: `session`
    /// is the session of the range, or none for the whole ledger, and `damaged`
    /// the files that could not be read.
    pub fn against(&self, session: Option<&SessionId>, damaged: &Damaged) -> RangeUnreadable {
        match session {
            None => RangeUnreadable {
                withholding: self.total().saturating_add(damaged.count()),
                beside: 0,
            },
            Some(session) => RangeUnreadable {
                withholding: self.of_session(session),
                beside: self.unknown.saturating_add(damaged.count()),
            },
        }
    }
}

/// What could not be counted, as it bears on one range.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RangeUnreadable {
    withholding: u64,
    beside: u64,
}

impl RangeUnreadable {
    /// What counts against the range: a measure of it is withheld when this is
    /// above zero.
    pub fn withholding(&self) -> u64 {
        self.withholding
    }

    /// What is reported beside the range and does not withhold it: what could
    /// not be counted and may be of any session.
    pub fn beside(&self) -> u64 {
        self.beside
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link of a chain: its key, and the key it follows.
    type Link = (u8, Option<u8>);

    fn cut(items: Vec<Link>, unread: &[u8]) -> (Vec<Link>, Vec<Link>) {
        cut_after_unread(
            items,
            |item| &item.0,
            |item| item.1.as_ref(),
            |key| unread.contains(key),
        )
    }

    #[test]
    fn what_follows_an_unread_link_is_cut_to_the_end_of_its_chain() {
        // 1 <- 2 is unread <- 3 <- 4, and 5 <- 6 is another chain.
        let items = vec![
            (1, None),
            (4, Some(3)),
            (3, Some(2)),
            (5, None),
            (6, Some(5)),
        ];
        let (standing, cut_off) = cut(items, &[2]);
        assert_eq!(standing, vec![(1, None), (5, None), (6, Some(5))]);
        assert_eq!(cut_off, vec![(3, Some(2)), (4, Some(3))]);
    }

    #[test]
    fn a_link_that_follows_one_gone_but_not_unread_is_left_for_the_chain_to_judge() {
        let items = vec![(1, None), (3, Some(2))];
        let (standing, cut_off) = cut(items.clone(), &[9]);
        assert_eq!(standing, items);
        assert!(cut_off.is_empty());
    }

    #[test]
    fn a_link_held_is_not_cut_even_when_a_file_of_its_key_is_said_unread() {
        let items = vec![(1, None), (2, Some(1))];
        let (standing, cut_off) = cut(items.clone(), &[1]);
        assert_eq!(standing, items);
        assert!(cut_off.is_empty());
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid")
    }

    fn damaged(count: usize) -> Damaged {
        let mut files = Damaged::default();
        for number in 0..count {
            files.push(DamagedFile::new(
                format!("facts/v1/{number}.json"),
                "cut short".to_owned(),
            ));
        }
        files
    }

    fn counts() -> UnreadableCounts {
        let mut counts = UnreadableCounts::default();
        counts.add(Some(&session("s1")));
        counts.add(Some(&session("s1")));
        counts.add(Some(&session("s2")));
        counts.add(None);
        counts
    }

    #[test]
    fn records_are_counted_by_session_and_with_none() {
        let counts = counts();
        assert_eq!(counts.total(), 4);
        assert_eq!(counts.of_session(&session("s1")), 2);
        assert_eq!(counts.of_session(&session("s2")), 1);
        assert_eq!(counts.of_session(&session("s3")), 0);
        assert_eq!(counts.unknown(), 1);
        assert_eq!(counts.sessions().count(), 2);
    }

    #[test]
    fn the_whole_ledger_is_withheld_by_every_record_and_every_damaged_file() {
        let range = counts().against(None, &damaged(2));
        assert_eq!((range.withholding(), range.beside()), (6, 0));
    }

    #[test]
    fn a_session_is_withheld_by_its_own_records_only() {
        let range = counts().against(Some(&session("s1")), &damaged(0));
        assert_eq!(range.withholding(), 2);
        // The record of no session is told beside it, and that of s2 not at all.
        assert_eq!(range.beside(), 1);
    }

    #[test]
    fn a_damaged_file_is_reported_beside_a_session_and_does_not_withhold_it() {
        let range = counts().against(Some(&session("s3")), &damaged(3));
        assert_eq!((range.withholding(), range.beside()), (0, 4));
    }

    #[test]
    fn damaged_files_are_kept_in_order_and_counted() {
        let mut files = damaged(1);
        files.absorb(damaged(2));
        assert_eq!(files.count(), 3);
        assert!(!files.is_empty());
        assert_eq!(files.files()[0].location(), "facts/v1/0.json");
        assert_eq!(files.files()[0].reason(), "cut short");
        assert!(Damaged::default().is_empty());
    }
}
