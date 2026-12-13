//! A journal of HEAD (`logs/HEAD`): whether it is kept, which lines it holds, and
//! what each line says, told as the domain's values.
//!
//! Four decisions are made once each, here:
//!
//! - whether a journal is kept: [`kept_journal`], from what reading its file gave
//!   and the repository's setting;
//! - how lines are counted: [`complete_lines`], which the mark and the tail both
//!   count by;
//! - what a line says: [`parse_line`], with [`entry_kind`] for the words;
//! - what a kept journal is as a mark, as a state now and as a tail: the three
//!   functions that read a [`KeptJournal`].
//!
//! The name, the mail and the time of a line, and the subject of a message that
//! follows its words, are not read into any value (ADR-64).

use std::io;
use std::num::NonZeroU64;

use crate::domain::commit::{CommitHash, EntryKind, JournalEntry, ObjectHash};
use crate::domain::journal::{
    JournalMark, JournalPlace, NoPositionAtMark, NowState, Position, Tail,
};

use super::open::{RefFormat, Setting};

/// The characters of the name of an object of the SHA-1 object format.
const HASH_LEN: usize = 40;

/// What a repository keeps of one journal.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum KeptJournal {
    /// The file, which holds at least one line that ends in a newline.
    Present(Vec<u8>),
    /// The journal is on and holds no line yet.
    NoEntries,
    /// The journal is not kept.
    Off,
    /// What it is could not be told.
    Unreadable,
}

/// What is kept of a journal, from what reading its file gave (`file`), what
/// `core.logAllRefUpdates` says, whether the repository is bare, and how it
/// stores its references.
///
/// A file that is there is read whatever the setting says: git appends to a
/// journal that exists even when it is set off. A file that is not there is told
/// by the setting, and when there is none by git's default: kept in a repository
/// with a working directory and not in a bare one.
pub(super) fn kept_journal(
    file: io::Result<Vec<u8>>,
    setting: Setting,
    bare: bool,
    format: RefFormat,
) -> KeptJournal {
    if format != RefFormat::Files {
        return KeptJournal::Unreadable;
    }
    match file {
        // A fragment that is not ended by a newline is a line being written.
        Ok(bytes) if complete_lines(&bytes).is_empty() => KeptJournal::NoEntries,
        Ok(bytes) => KeptJournal::Present(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => match setting {
            Setting::On => KeptJournal::NoEntries,
            Setting::Off => KeptJournal::Off,
            Setting::Unset if bare => KeptJournal::Off,
            Setting::Unset => KeptJournal::NoEntries,
            Setting::Unknown => KeptJournal::Unreadable,
        },
        Err(_) => KeptJournal::Unreadable,
    }
}

/// What the hook before a call keeps of a journal: its newest line and the number
/// of its lines, or why there is no position.
pub(super) fn mark(kept: KeptJournal) -> JournalMark {
    match kept {
        KeptJournal::Present(bytes) => match newest(&bytes) {
            Some(position) => JournalMark::Kept(position),
            None => JournalMark::NoPosition(NoPositionAtMark::Unreadable),
        },
        KeptJournal::NoEntries => JournalMark::NoPosition(NoPositionAtMark::NoEntries),
        KeptJournal::Off => JournalMark::NoPosition(NoPositionAtMark::Off),
        KeptJournal::Unreadable => JournalMark::NoPosition(NoPositionAtMark::Unreadable),
    }
}

/// What the hook after a call lists of a journal: none for one that is off.
pub(super) fn now_state(kept: &KeptJournal) -> Option<NowState> {
    match kept {
        KeptJournal::Present(_) | KeptJournal::NoEntries => Some(NowState::On),
        KeptJournal::Off => None,
        KeptJournal::Unreadable => Some(NowState::Unreadable),
    }
}

/// What a journal holds from `place`, as the domain asks.
pub(super) fn tail(kept: &KeptJournal, place: JournalPlace) -> Tail {
    match kept {
        KeptJournal::Present(bytes) => tail_of(bytes, place),
        KeptJournal::NoEntries => Tail::Entries(Vec::new()),
        KeptJournal::Off => Tail::Off,
        KeptJournal::Unreadable => Tail::Unreadable,
    }
}

/// The lines of `bytes` that end in a newline, oldest first. What follows the last
/// newline is a line that is being written, and is not counted. The one place
/// lines are counted.
fn complete_lines(bytes: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    // What is after the last newline is that fragment, or nothing.
    lines.pop();
    lines
}

/// The newest line, at the place that is the number of lines.
fn newest(bytes: &[u8]) -> Option<Position> {
    let lines = complete_lines(bytes);
    let newest = lines.last()?;
    let place = NonZeroU64::new(u64::try_from(lines.len()).ok()?)?;
    Some(Position::new(JournalPlace::new(place), parse_line(newest)?))
}

/// What `bytes` hold from `place` to the newest line, oldest first: the first is
/// the line at `place`, which is the line a mark counted. Lines before it are not
/// read. A line that cannot be read makes all of them unreadable.
fn tail_of(bytes: &[u8], place: JournalPlace) -> Tail {
    let lines = complete_lines(bytes);
    let from = usize::try_from(place.get().get() - 1).ok();
    let Some(wanted) = from.and_then(|from| lines.get(from..)) else {
        return Tail::Entries(Vec::new());
    };
    match wanted
        .iter()
        .map(|line| parse_line(line))
        .collect::<Option<Vec<_>>>()
    {
        Some(entries) => Tail::Entries(entries),
        None => Tail::Unreadable,
    }
}

/// The entry one line says, or none when the line is not in the form git writes
/// or says no commit.
///
/// A line is the old name, a space, the new name, a space, the name and mail and
/// time of whoever moved HEAD, and, after a tab, the words of why. The line git
/// writes for a worktree it has just added has no tab and no words.
fn parse_line(line: &[u8]) -> Option<JournalEntry> {
    let old = line.get(..HASH_LEN)?;
    if *line.get(HASH_LEN)? != b' ' {
        return None;
    }
    let new = line.get(HASH_LEN + 1..2 * HASH_LEN + 1)?;
    let rest = line.get(2 * HASH_LEN + 1..)?;
    if *rest.first()? != b' ' {
        return None;
    }
    // All zeros is git's name for no object: no commit before the first entry, and
    // an entry that moved HEAD to no commit is not one the domain can say.
    if is_zero(new) {
        return None;
    }
    let old = if is_zero(old) {
        None
    } else {
        Some(commit_of(old)?)
    };
    let message = rest
        .iter()
        .position(|byte| *byte == b'\t')
        .map(|tab| String::from_utf8_lossy(&rest[tab + 1..]).into_owned());
    let kind = entry_kind(message.as_deref(), old)?;
    Some(JournalEntry::new(commit_of(new)?, kind))
}

/// Whether the name is all zeros.
fn is_zero(name: &[u8]) -> bool {
    name.iter().all(|byte| *byte == b'0')
}

/// The name of a commit, from the characters of a line.
fn commit_of(name: &[u8]) -> Option<CommitHash> {
    let text = std::str::from_utf8(name).ok()?;
    let object = ObjectHash::try_from(text).ok()?;
    Some(CommitHash::from_object(object))
}

/// What the words of a journal's line say about the entry: an amend, a move of
/// HEAD to a commit that was there, or anything else. The one place these words
/// are told apart; words it does not know, and a line with none, are anything
/// else (ADR-70).
///
/// None only for an amend whose old value is all zeros, which names no commit it
/// replaced and so is not an entry the domain can say.
fn entry_kind(message: Option<&str>, old: Option<CommitHash>) -> Option<EntryKind> {
    const MOVED: [&str; 4] = [
        "checkout: moving from ",
        "reset: moving to ",
        "rebase (start): checkout ",
        "rebase (finish): returning to ",
    ];
    let Some(message) = message else {
        return Some(EntryKind::Other { old });
    };
    if message.starts_with("commit (amend): ") {
        return old.map(|replaced| EntryKind::Amend { replaced });
    }
    let fast_forward = message.ends_with(": Fast-forward")
        && (message.starts_with("merge ")
            || message.starts_with("pull ")
            || message.starts_with("pull:"));
    if fast_forward || MOVED.iter().any(|words| message.starts_with(words)) {
        return Some(EntryKind::Moved { old });
    }
    Some(EntryKind::Other { old })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::{commit, object};
    use crate::domain::journal::{
        HeadMarks, JournalId, JournalsNow, KeptOutcome, Lost, MarkedOutcome, NotRead,
    };
    use crate::domain::nonempty::NonEmpty;

    const ZERO: &str = "0000000000000000000000000000000000000000";

    /// A line as git writes it: the names, whoever moved HEAD, and the words.
    fn line(old: &str, new: &str, message: Option<&str>) -> String {
        let mut text = format!("{old} {new} Test <test@example.invalid> 1797033600 +0000");
        if let Some(message) = message {
            text.push('\t');
            text.push_str(message);
        }
        text.push('\n');
        text
    }

    fn name(byte: u8) -> String {
        object(byte).as_str().to_owned()
    }

    fn place(number: u64) -> JournalPlace {
        JournalPlace::new(NonZeroU64::new(number).expect("a place"))
    }

    #[test]
    fn the_words_of_a_line_tell_the_kind_of_its_entry() {
        let old = Some(commit(1));
        let cases: [(Option<&str>, Option<EntryKind>); 15] = [
            (
                Some("commit (amend): third amended"),
                Some(EntryKind::Amend {
                    replaced: commit(1),
                }),
            ),
            (
                Some("checkout: moving from main to feat"),
                Some(EntryKind::Moved { old: old.clone() }),
            ),
            (
                Some("checkout: moving from main to HEAD"),
                Some(EntryKind::Moved { old: old.clone() }),
            ),
            (
                Some("reset: moving to HEAD~1"),
                Some(EntryKind::Moved { old: old.clone() }),
            ),
            (
                Some("merge feat: Fast-forward"),
                Some(EntryKind::Moved { old: old.clone() }),
            ),
            (
                Some("pull: Fast-forward"),
                Some(EntryKind::Moved { old: old.clone() }),
            ),
            (
                Some("pull origin main: Fast-forward"),
                Some(EntryKind::Moved { old: old.clone() }),
            ),
            (
                Some("rebase (start): checkout main"),
                Some(EntryKind::Moved { old: old.clone() }),
            ),
            (
                Some("rebase (finish): returning to refs/heads/side"),
                Some(EntryKind::Moved { old: old.clone() }),
            ),
            (
                Some("commit: second subject"),
                Some(EntryKind::Other { old: old.clone() }),
            ),
            (
                Some("commit (initial): first"),
                Some(EntryKind::Other { old: old.clone() }),
            ),
            (
                Some("cherry-pick: on feat"),
                Some(EntryKind::Other { old: old.clone() }),
            ),
            (
                Some("rebase (pick): on side"),
                Some(EntryKind::Other { old: old.clone() }),
            ),
            (None, Some(EntryKind::Other { old: old.clone() })),
            (
                Some("merge feat: Merge made by the 'ort' strategy."),
                Some(EntryKind::Other { old: old.clone() }),
            ),
        ];
        for (message, expected) in cases {
            assert_eq!(entry_kind(message, old.clone()), expected, "{message:?}");
        }
        assert_eq!(
            entry_kind(Some("a word nobody knows"), old.clone()),
            Some(EntryKind::Other { old })
        );
    }

    #[test]
    fn an_amend_with_no_old_value_is_not_an_entry() {
        assert_eq!(entry_kind(Some("commit (amend): x"), None), None);
        assert_eq!(
            entry_kind(Some("commit (initial): x"), None),
            Some(EntryKind::Other { old: None })
        );
    }

    #[test]
    fn a_line_is_read_whatever_the_name_holds_and_with_or_without_words() {
        let first = line(ZERO, &name(1), Some("commit (initial): first"));
        let spaced = format!(
            "{} {} Some One With Spaces <x@example.invalid> 1797033600 +0000\tcommit: x\n",
            name(1),
            name(2)
        );
        let none = line(ZERO, &name(3), None);
        let entry = |bytes: &str| parse_line(bytes.trim_end_matches('\n').as_bytes());
        assert_eq!(
            entry(&first),
            Some(JournalEntry::new(commit(1), EntryKind::Other { old: None }))
        );
        assert_eq!(
            entry(&spaced),
            Some(JournalEntry::new(
                commit(2),
                EntryKind::Other {
                    old: Some(commit(1))
                }
            ))
        );
        assert_eq!(
            entry(&none),
            Some(JournalEntry::new(commit(3), EntryKind::Other { old: None }))
        );
    }

    #[test]
    fn a_line_in_another_form_is_not_read() {
        let sha256 = format!(
            "{} {} A <a@example.invalid> 1 +0000\tx",
            "1".repeat(64),
            "2".repeat(64)
        );
        let cases = [
            sha256,
            line(ZERO, &name(2), Some("commit (amend): x")),
            line(&name(1), ZERO, Some("commit: x")),
            line(&name(1), &name(2), Some("commit: x")).replace(&name(2), &"G".repeat(40)),
            format!("{} {}", name(1), name(2)),
            String::new(),
        ];
        for text in cases {
            let text = text.trim_end_matches('\n');
            assert_eq!(parse_line(text.as_bytes()), None, "{text:?}");
        }
    }

    #[test]
    fn a_fragment_after_the_last_newline_is_not_a_line() {
        let cases: [(&[u8], usize); 5] = [
            (b"", 0),
            (b"a", 0),
            (b"a\n", 1),
            (b"a\nb", 1),
            (b"a\n\nb\n", 3),
        ];
        for (bytes, count) in cases {
            assert_eq!(complete_lines(bytes).len(), count, "{bytes:?}");
        }
    }

    #[test]
    fn what_is_kept_is_told_from_the_file_the_setting_and_the_repository() {
        let some = || Ok(line(ZERO, &name(1), Some("commit (initial): x")).into_bytes());
        let missing = || Err(io::Error::from(io::ErrorKind::NotFound));
        let denied = || Err(io::Error::from(io::ErrorKind::PermissionDenied));
        let present =
            KeptJournal::Present(line(ZERO, &name(1), Some("commit (initial): x")).into_bytes());
        type Case = (io::Result<Vec<u8>>, Setting, bool, RefFormat, KeptJournal);
        let cases: Vec<Case> = vec![
            (
                some(),
                Setting::On,
                false,
                RefFormat::Other,
                KeptJournal::Unreadable,
            ),
            (some(), Setting::On, false, RefFormat::Files, present),
            // A file that is there is read, whatever the setting.
            (
                some(),
                Setting::Off,
                true,
                RefFormat::Files,
                KeptJournal::Present(
                    line(ZERO, &name(1), Some("commit (initial): x")).into_bytes(),
                ),
            ),
            (
                Ok(Vec::new()),
                Setting::Off,
                false,
                RefFormat::Files,
                KeptJournal::NoEntries,
            ),
            (
                Ok(b"0000".to_vec()),
                Setting::On,
                false,
                RefFormat::Files,
                KeptJournal::NoEntries,
            ),
            (
                missing(),
                Setting::On,
                true,
                RefFormat::Files,
                KeptJournal::NoEntries,
            ),
            (
                missing(),
                Setting::Off,
                false,
                RefFormat::Files,
                KeptJournal::Off,
            ),
            (
                missing(),
                Setting::Unset,
                true,
                RefFormat::Files,
                KeptJournal::Off,
            ),
            (
                missing(),
                Setting::Unset,
                false,
                RefFormat::Files,
                KeptJournal::NoEntries,
            ),
            (
                missing(),
                Setting::Unknown,
                false,
                RefFormat::Files,
                KeptJournal::Unreadable,
            ),
            (
                denied(),
                Setting::On,
                false,
                RefFormat::Files,
                KeptJournal::Unreadable,
            ),
            (
                Err(io::Error::other("is a directory")),
                Setting::On,
                false,
                RefFormat::Files,
                KeptJournal::Unreadable,
            ),
        ];
        for (index, (file, setting, bare, format, expected)) in cases.into_iter().enumerate() {
            assert_eq!(
                kept_journal(file, setting, bare, format),
                expected,
                "case {index}"
            );
        }
    }

    #[test]
    fn a_kept_journal_is_a_mark_a_state_and_a_tail() {
        let bytes = [
            line(ZERO, &name(1), Some("commit (initial): first")),
            line(&name(1), &name(2), Some("commit: second")),
        ]
        .concat()
        .into_bytes();
        let kept = || KeptJournal::Present(bytes.clone());
        match mark(kept()) {
            JournalMark::Kept(position) => {
                assert_eq!(position.newest_at(), place(2));
                assert_eq!(
                    position.newest(),
                    &JournalEntry::new(
                        commit(2),
                        EntryKind::Other {
                            old: Some(commit(1))
                        }
                    )
                );
            }
            other => panic!("expected a position, got {other:?}"),
        }
        assert_eq!(now_state(&kept()), Some(NowState::On));
        assert_eq!(
            tail(&kept(), place(2)),
            Tail::Entries(vec![JournalEntry::new(
                commit(2),
                EntryKind::Other {
                    old: Some(commit(1))
                }
            )])
        );
        assert_eq!(tail(&kept(), place(3)), Tail::Entries(Vec::new()));

        let no_position = |why| JournalMark::NoPosition(why);
        assert_eq!(
            mark(KeptJournal::NoEntries),
            no_position(NoPositionAtMark::NoEntries)
        );
        assert_eq!(mark(KeptJournal::Off), no_position(NoPositionAtMark::Off));
        assert_eq!(
            mark(KeptJournal::Unreadable),
            no_position(NoPositionAtMark::Unreadable)
        );
        assert_eq!(now_state(&KeptJournal::NoEntries), Some(NowState::On));
        assert_eq!(now_state(&KeptJournal::Off), None);
        assert_eq!(
            now_state(&KeptJournal::Unreadable),
            Some(NowState::Unreadable)
        );
        assert_eq!(
            tail(&KeptJournal::NoEntries, place(1)),
            Tail::Entries(Vec::new())
        );
        assert_eq!(tail(&KeptJournal::Off, place(1)), Tail::Off);
        assert_eq!(tail(&KeptJournal::Unreadable, place(1)), Tail::Unreadable);
        // A journal whose newest line cannot be read has no position.
        let broken = KeptJournal::Present(b"not a line\n".to_vec());
        assert_eq!(mark(broken), no_position(NoPositionAtMark::Unreadable));
    }

    #[test]
    fn a_line_before_the_place_may_be_broken_and_one_from_it_may_not() {
        let bytes = [
            "broken\n".to_owned(),
            line(&name(1), &name(2), Some("commit: second")),
            "broken\n".to_owned(),
        ]
        .concat()
        .into_bytes();
        assert_eq!(
            tail_of(&bytes, place(2)),
            Tail::Unreadable,
            "the line after the place is broken"
        );
        assert_eq!(
            tail_of(&bytes[..bytes.len() - "broken\n".len()], place(2)),
            Tail::Entries(vec![JournalEntry::new(
                commit(2),
                EntryKind::Other {
                    old: Some(commit(1))
                }
            )])
        );
        // From the first line on, the broken one is in what is read.
        assert_eq!(tail_of(&bytes, place(1)), Tail::Unreadable);
    }

    /// A reading one line off is a lost position, and the right place is not: the
    /// bytes are those git writes for a `checkout -b` and a commit after it.
    #[test]
    fn a_reading_one_line_off_is_a_lost_position() {
        let before = [
            line(ZERO, &name(1), Some("commit (initial): first")),
            line(
                &name(1),
                &name(1),
                Some("checkout: moving from main to feat"),
            ),
        ]
        .concat();
        let after = format!(
            "{before}{}",
            line(&name(1), &name(2), Some("commit: second"))
        )
        .into_bytes();
        let id = JournalId::from_sha256(&[7; 32]);
        let marks = HeadMarks::new(
            NonEmpty::new(vec![(id, mark(KeptJournal::Present(before.into_bytes())))])
                .expect("one mark"),
        )
        .expect("one journal");
        let nobody = JournalsNow::new(Vec::new()).expect("no journals");

        let read = |shift: i64| {
            let spans = marks.since(&nobody, |question| {
                let at =
                    i64::try_from(question.read_from().get().get()).expect("a small place") + shift;
                let at = u64::try_from(at).expect("a place");
                tail_of(&after, place(at))
            });
            spans.marked()[&id].clone()
        };
        let kept = JournalEntry::new(
            commit(2),
            EntryKind::Other {
                old: Some(commit(1)),
            },
        );
        assert_eq!(
            read(0),
            MarkedOutcome::Kept {
                at: place(2),
                outcome: KeptOutcome::Added(vec![kept])
            }
        );
        let differs = MarkedOutcome::Kept {
            at: place(2),
            outcome: KeptOutcome::NotRead(NotRead::Lost(Lost::EntryDiffers)),
        };
        assert_eq!(read(1), differs, "one line late");
        assert_eq!(read(-1), differs, "one line early");
    }
}
