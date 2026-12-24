//! What git says about commits, as values: the name of an object, a commit, a
//! short hash, what the repository answered for a short hash, and one entry of
//! a journal of HEAD.
//!
//! The module does not know git's words (`commit (amend):`, `rev-parse`): an
//! edge translates them into these types. Which run a commit belongs to is not
//! decided here. The position in a journal and what was added since it are in
//! the `journal` module.
//!
//! ```text
//! &str --TryFrom--> ObjectHash | ShortHash
//!        \--------> ObjectHashError | ShortHashError       characters first, then length
//! ObjectHash --CommitHash::from_object--> CommitHash      the repository said it is a commit
//!
//! HashLookup::new(asked, candidates) --> HashLookup        every candidate begins with asked
//!                                   \--> HashLookupError   one does not: not an answer to asked
//! HashLookup::resolve:  none              -> Unresolved(NotFound)
//!                       one, a commit     -> One(CommitHash)
//!                       one, not a commit -> Unresolved(NotACommit)
//!                       two or more       -> Unresolved(Several { first, rest })
//!
//! JournalEntry { new, kind }   one entry of a journal of HEAD
//!   kind: Amend { replaced }   an amend always names the commit it replaced
//!       | Moved { old }        HEAD moved to a commit that was there; no commit made (ADR-70)
//!       | Other { old }        anything else, an entry the edge cannot tell included;
//!                              no old for the first entry
//!
//! Presence: Present | Missing | Unreadable(why)   what a repository says of a commit
//! ```
//!
//! Invariants:
//!
//! - An [`ObjectHash`] is 40 lowercase hexadecimal characters, the full hash
//!   of REQ-10, and a [`ShortHash`] is 4 to 40 of them. Each has one form, so
//!   whether a name begins with a short hash is one comparison of text.
//! - A [`CommitHash`] carries the repository's statement that an object is a
//!   commit. The domain does not check it: whoever hands over the repository's
//!   answer makes the claim.
//! - Every candidate of a [`HashLookup`] begins with the short hash asked, and
//!   they are kept in the order the repository listed them, none removed. Which
//!   commit a short hash is, or why it is none, is decided by
//!   [`HashLookup::resolve`] alone (ADR-60, REQ-10). A short hash that does not
//!   resolve is not linked.
//! - A [`JournalEntry`] holds what ADR-64 and ADR-70 keep of an entry: the old
//!   and the new value, and whether it is an amend or only moved HEAD. An amend
//!   entry always names the commit it replaced, and the type has no way to say
//!   otherwise.
//!
//! Limits: only the 40-character names of the SHA-1 object format are handled.
//! An entry says whether it is an amend, whether it only moved HEAD, and nothing
//! finer: a commit and a merge look the same (ADR-64, ADR-70).
//!
//! # Errors
//!
//! - [`ObjectHashError::NotLowerHex`] and [`ObjectHashError::WrongLength`]: the
//!   text is not a name git printed. The field being read is the wrong one, or
//!   it is read wrongly. A hash in capitals is not lowered at the edge: find
//!   where it came from.
//! - [`ShortHashError::NotLowerHex`], [`ShortHashError::TooShort`] and
//!   [`ShortHashError::TooLong`]: the text is not a short hash as git prints it.
//!   The parse of the line it was found in is wrong.
//! - [`HashLookupError::NotAPrefix`]: the repository's answer does not fit the
//!   question that was asked. The question was put, or the answer read, wrongly;
//!   this is a fault of the reader and says nothing about a link.

use super::nonempty::NonEmpty;

/// The length of the name of an object: the characters of a SHA-1 in
/// hexadecimal. The messages of the errors are made from it.
const OBJECT_HASH_LEN: usize = 40;

/// The fewest characters a short hash has: git's least abbreviation.
const SHORT_HASH_MIN: usize = 4;

/// Whether every character is one of `0-9` and `a-f`. The empty text is.
///
/// After it holds, the text is ASCII, so its length in bytes is its length in
/// characters.
fn is_lower_hex(text: &str) -> bool {
    text.bytes().all(is_lower_hex_digit)
}

/// Whether the byte is one of `0-9` and `a-f`.
fn is_lower_hex_digit(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

/// Whether a commit is in the repository asked of it (ADR-145).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    /// It is there.
    Present,
    /// It is not.
    Missing,
    /// The repository could not say; the words say why.
    Unreadable(String),
}

/// The name of a git object: 40 lowercase hexadecimal characters (REQ-10).
///
/// It names an object of any type; [`CommitHash`] is the one the repository
/// said is a commit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectHash(String);

impl ObjectHash {
    /// The name as text, exactly as it was given.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for ObjectHash {
    type Error = ObjectHashError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        if !is_lower_hex(text) {
            return Err(ObjectHashError::NotLowerHex);
        }
        if text.len() != OBJECT_HASH_LEN {
            return Err(ObjectHashError::WrongLength);
        }
        Ok(Self(text.to_owned()))
    }
}

/// Why a text is not the name of an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ObjectHashError {
    /// A character is not one of `0-9` and `a-f`.
    #[error("an object hash is lowercase hexadecimal")]
    NotLowerHex,
    /// The text is lowercase hexadecimal but not exactly 40 characters.
    #[error("an object hash is exactly {} characters", OBJECT_HASH_LEN)]
    WrongLength,
}

/// An object the repository said is a commit: the other end of a link (REQ-10).
///
/// The only way to make one is [`CommitHash::from_object`], where the caller
/// states that the repository said so.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitHash(ObjectHash);

impl CommitHash {
    /// Marks `object` as a commit. The caller states that the repository said so;
    /// nothing here can check it.
    pub fn from_object(object: ObjectHash) -> Self {
        Self(object)
    }

    /// The commit's name.
    pub fn as_object(&self) -> &ObjectHash {
        &self.0
    }

    /// The commit's name as text.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// The first characters of an object's name, as git prints it: 4 to 40 lowercase
/// hexadecimal characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShortHash(String);

impl ShortHash {
    /// The short hash as text, exactly as it was given.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for ShortHash {
    type Error = ShortHashError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        if !is_lower_hex(text) {
            return Err(ShortHashError::NotLowerHex);
        }
        if text.len() < SHORT_HASH_MIN {
            return Err(ShortHashError::TooShort);
        }
        if text.len() > OBJECT_HASH_LEN {
            return Err(ShortHashError::TooLong);
        }
        Ok(Self(text.to_owned()))
    }
}

/// Why a text is not a short hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ShortHashError {
    /// A character is not one of `0-9` and `a-f`.
    #[error("a short hash is lowercase hexadecimal")]
    NotLowerHex,
    /// Fewer than 4 characters, the empty text included.
    #[error("a short hash has at least {} characters", SHORT_HASH_MIN)]
    TooShort,
    /// More than 40 characters.
    #[error("a short hash has at most {} characters", OBJECT_HASH_LEN)]
    TooLong,
}

/// What one object found for a short hash is, as the repository said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Candidate {
    /// A commit.
    Commit(CommitHash),
    /// An object of another type: a tree, a blob or a tag.
    Other(ObjectHash),
}

impl Candidate {
    /// The object's name, whatever its type.
    pub fn object(&self) -> &ObjectHash {
        match self {
            Self::Commit(commit) => commit.as_object(),
            Self::Other(object) => object,
        }
    }
}

/// What the repository answered, at the hook, when asked for every object whose
/// name begins with a short hash (ADR-60): the short hash asked, and the objects
/// as the repository listed them.
///
/// Every candidate begins with the short hash asked, so a value of this type is
/// always an answer to its own question. It resolves with
/// [`HashLookup::resolve`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashLookup {
    asked: ShortHash,
    candidates: Vec<Candidate>,
}

impl HashLookup {
    /// The answer to `asked`, as the repository listed it; an empty list means
    /// the repository found none.
    ///
    /// The candidates are kept in the order given, with none removed or merged.
    ///
    /// # Errors
    ///
    /// [`HashLookupError::NotAPrefix`] when a candidate's name does not begin
    /// with `asked`: the list is not the answer to this question.
    pub fn new(
        asked: ShortHash,
        candidates: Vec<Candidate>,
    ) -> Result<HashLookup, HashLookupError> {
        if candidates
            .iter()
            .any(|candidate| !begins_with(candidate.object(), &asked))
        {
            return Err(HashLookupError::NotAPrefix);
        }
        Ok(Self { asked, candidates })
    }

    /// The short hash that was asked.
    pub fn asked(&self) -> &ShortHash {
        &self.asked
    }

    /// The objects the repository listed, in its order.
    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// What the short hash resolves to: the one rule that decides it (ADR-60,
    /// REQ-10).
    ///
    /// Exactly one object, a commit, is the commit named. None, several (the
    /// same object listed twice included) and one that is not a commit leave the
    /// short hash unresolved, each for its own reason. There is no error: a short
    /// hash that does not resolve is an answer of the rule.
    pub fn resolve(&self) -> Resolved {
        match self.candidates.as_slice() {
            [] => Resolved::Unresolved(UnresolvedReason::NotFound),
            [Candidate::Commit(commit)] => Resolved::One(commit.clone()),
            [Candidate::Other(object)] => {
                Resolved::Unresolved(UnresolvedReason::NotACommit(object.clone()))
            }
            [first, second, tail @ ..] => Resolved::Unresolved(UnresolvedReason::Several {
                first: first.object().clone(),
                rest: NonEmpty::with_head(
                    second.object().clone(),
                    tail.iter()
                        .map(|candidate| candidate.object().clone())
                        .collect(),
                ),
            }),
        }
    }
}

/// Whether `object`'s name begins with `short`.
fn begins_with(object: &ObjectHash, short: &ShortHash) -> bool {
    object.as_str().starts_with(short.as_str())
}

/// Why an answer of the repository cannot be the answer to the short hash asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HashLookupError {
    /// A candidate's name does not begin with the short hash asked.
    #[error("a candidate does not begin with the short hash asked")]
    NotAPrefix,
}

/// What a short hash resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// Exactly one object begins with the short hash, and it is a commit.
    One(CommitHash),
    /// Anything else. The short hash is not linked, as an estimate or otherwise
    /// (ADR-60).
    Unresolved(UnresolvedReason),
}

/// Why a short hash did not resolve: ADR-60's none, several, or one that is not
/// a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnresolvedReason {
    /// The repository found no object.
    NotFound,
    /// The repository listed two or more candidates, the same object twice
    /// included, in the order it listed them.
    Several {
        /// The object listed first.
        first: ObjectHash,
        /// The others, in the order listed; there is at least one.
        rest: NonEmpty<ObjectHash>,
    },
    /// The repository found one object, and it is not a commit.
    NotACommit(ObjectHash),
}

/// Whether an entry of a journal of HEAD is an amend, only moved HEAD to a commit
/// that was there (ADR-70), or neither, with the commit HEAD moved from. Git's
/// words (`commit (amend):`) are translated at the edge.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// An amend: the new commit took the place of `replaced` (ADR-62). An amend
    /// always replaces a commit, so there is no amend without one.
    Amend {
        /// The commit the amend replaced: the one HEAD moved from.
        replaced: CommitHash,
    },
    /// HEAD moved to a commit that was there before, as the journal states it
    /// (a checkout, a reset, a fast-forward): the entry made no commit (ADR-70).
    Moved {
        /// The commit HEAD moved from; `None` for the first entry of a journal,
        /// whose old value is all zeros.
        old: Option<CommitHash>,
    },
    /// Anything else that moved HEAD: a commit, a merge commit, a cherry-pick, a
    /// revert, and an entry whose words the edge does not know.
    Other {
        /// The commit HEAD moved from; `None` for the first entry of a journal,
        /// whose old value is all zeros.
        old: Option<CommitHash>,
    },
}

/// One entry of a journal of HEAD: the commit HEAD moved to, and whether it was
/// an amend, with the commit it moved from (ADR-64: the old and the new value,
/// and whether it is an amend or only moved HEAD (ADR-70)).
///
/// It makes no judgement, so it cannot fail to be built. That an amend names
/// what it replaced is held by [`EntryKind::Amend`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JournalEntry {
    new: CommitHash,
    kind: EntryKind,
}

impl JournalEntry {
    /// The entry that moved HEAD to `new`, of the given kind.
    pub fn new(new: CommitHash, kind: EntryKind) -> Self {
        Self { new, kind }
    }

    /// The commit HEAD moved to.
    pub fn new_commit(&self) -> &CommitHash {
        &self.new
    }

    /// Whether the entry is an amend, only moved HEAD, or neither, and the commit
    /// HEAD moved from.
    pub fn kind(&self) -> &EntryKind {
        &self.kind
    }
}

/// Builders of hashes and entries for tests in this crate.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use crate::domain::hex::lower_hex;

    /// The object whose 20 bytes are all `byte`.
    pub(crate) fn object(byte: u8) -> ObjectHash {
        ObjectHash::try_from(lower_hex(&[byte; 20]).as_str()).expect("a valid object hash")
    }

    /// The commit whose 20 bytes are all `byte`.
    pub(crate) fn commit(byte: u8) -> CommitHash {
        CommitHash::from_object(object(byte))
    }

    /// The first `len` characters of `object`.
    pub(crate) fn short_of(object: &ObjectHash, len: usize) -> ShortHash {
        ShortHash::try_from(&object.as_str()[..len]).expect("a valid short hash")
    }

    /// An amend entry: `new` took the place of `replaced`.
    pub(crate) fn amended(replaced: u8, new: u8) -> JournalEntry {
        JournalEntry::new(
            commit(new),
            EntryKind::Amend {
                replaced: commit(replaced),
            },
        )
    }

    /// An entry that is not an amend and does not only move HEAD: HEAD moved from
    /// `old` (none for the first entry) to `new`.
    pub(crate) fn made(old: Option<u8>, new: u8) -> JournalEntry {
        JournalEntry::new(
            commit(new),
            EntryKind::Other {
                old: old.map(commit),
            },
        )
    }

    /// An entry that only moved HEAD to a commit that was there (ADR-70): HEAD
    /// moved from `old` (none for the first entry) to `new`.
    pub(crate) fn checked_out(old: Option<u8>, new: u8) -> JournalEntry {
        JournalEntry::new(
            commit(new),
            EntryKind::Moved {
                old: old.map(commit),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{amended, checked_out, commit, made, object, short_of};
    use super::*;
    use crate::domain::hex::lower_hex;

    /// An object whose name begins with `prefix` and ends in `byte` repeated,
    /// to 40 characters. `prefix` is 4 characters.
    fn with_prefix(prefix: &str, byte: u8) -> ObjectHash {
        let text = format!("{prefix}{}", lower_hex(&[byte; 18]));
        ObjectHash::try_from(text.as_str()).expect("a valid object hash")
    }

    fn short(text: &str) -> ShortHash {
        ShortHash::try_from(text).expect("a valid short hash")
    }

    #[test]
    fn an_object_hash_is_checked_by_character_and_then_by_length() {
        let valid = "0123456789abcdef0123456789abcdef01234567";
        let cases: Vec<(String, Option<ObjectHashError>)> = vec![
            (valid.to_owned(), None),
            ("a".repeat(39), Some(ObjectHashError::WrongLength)),
            ("a".repeat(41), Some(ObjectHashError::WrongLength)),
            (String::new(), Some(ObjectHashError::WrongLength)),
            (
                format!("A{}", "a".repeat(39)),
                Some(ObjectHashError::NotLowerHex),
            ),
            (
                format!("g{}", "a".repeat(39)),
                Some(ObjectHashError::NotLowerHex),
            ),
            // 40 bytes but 39 characters.
            (
                format!("{}é", "a".repeat(38)),
                Some(ObjectHashError::NotLowerHex),
            ),
            // 40 bytes but 20 characters: the length is never reached.
            ("é".repeat(20), Some(ObjectHashError::NotLowerHex)),
            // Wrong in both ways: the character is told first.
            ("abé".to_owned(), Some(ObjectHashError::NotLowerHex)),
        ];
        assert_eq!(cases.len(), 9);
        for (text, error) in cases {
            let expected = match error {
                None => Ok(text.clone()),
                Some(error) => Err(error),
            };
            let got = ObjectHash::try_from(text.as_str()).map(|hash| hash.as_str().to_owned());
            assert_eq!(got, expected, "{text:?}");
        }
    }

    #[test]
    fn a_short_hash_is_checked_by_character_and_then_by_length() {
        let cases: Vec<(String, Option<ShortHashError>)> = vec![
            ("abcd".to_owned(), None),
            ("0123456789abcdef0123456789abcdef01234567".to_owned(), None),
            ("abc".to_owned(), Some(ShortHashError::TooShort)),
            (String::new(), Some(ShortHashError::TooShort)),
            ("a".repeat(41), Some(ShortHashError::TooLong)),
            ("ABCD".to_owned(), Some(ShortHashError::NotLowerHex)),
            ("abcz".to_owned(), Some(ShortHashError::NotLowerHex)),
            // 4 bytes but 3 characters.
            ("abé".to_owned(), Some(ShortHashError::NotLowerHex)),
            // 42 bytes: the length is never reached.
            (
                format!("ab{}", "é".repeat(20)),
                Some(ShortHashError::NotLowerHex),
            ),
        ];
        assert_eq!(cases.len(), 9);
        for (text, error) in cases {
            let expected = match error {
                None => Ok(text.clone()),
                Some(error) => Err(error),
            };
            let got = ShortHash::try_from(text.as_str()).map(|hash| hash.as_str().to_owned());
            assert_eq!(got, expected, "{text:?}");
        }
    }

    #[test]
    fn a_commit_hash_reads_back_its_object() {
        let commit = commit(7);
        assert_eq!(commit.as_object(), &object(7));
        assert_eq!(commit.as_str(), object(7).as_str());
    }

    #[test]
    fn a_lookup_refuses_a_candidate_that_does_not_begin_with_the_short_hash() {
        let c1 = with_prefix("abcd", 1);
        let c2 = with_prefix("abcd", 2);
        let other = object(2);
        let seven = short_of(&object(1), 7);

        let cases: Vec<(ShortHash, Vec<Candidate>, bool)> = vec![
            (seven.clone(), vec![], true),
            (
                seven.clone(),
                vec![Candidate::Commit(CommitHash::from_object(object(1)))],
                true,
            ),
            (
                seven,
                vec![Candidate::Commit(CommitHash::from_object(other.clone()))],
                false,
            ),
            (
                short("abcd"),
                vec![
                    Candidate::Commit(CommitHash::from_object(c1.clone())),
                    Candidate::Commit(CommitHash::from_object(other)),
                ],
                false,
            ),
            (
                short("abcd"),
                vec![
                    Candidate::Other(c2),
                    Candidate::Commit(CommitHash::from_object(c1)),
                ],
                true,
            ),
        ];
        assert_eq!(cases.len(), 5);
        for (index, (asked, candidates, accepted)) in cases.into_iter().enumerate() {
            let got = HashLookup::new(asked.clone(), candidates.clone());
            if accepted {
                let lookup = got.unwrap_or_else(|error| panic!("case {index}: {error}"));
                assert_eq!(lookup.asked(), &asked, "case {index}");
                assert_eq!(lookup.candidates(), candidates.as_slice(), "case {index}");
            } else {
                assert_eq!(got, Err(HashLookupError::NotAPrefix), "case {index}");
            }
        }
    }

    #[test]
    fn a_short_hash_resolves_by_what_the_repository_listed() {
        let c = commit(1);
        let seven = short_of(&object(1), 7);
        let full = short_of(&object(1), 40);
        let o = object(1);

        let shared = |byte: u8| with_prefix("abcd", byte);
        let c1 = CommitHash::from_object(shared(1));
        let c2 = CommitHash::from_object(shared(2));
        let o3 = shared(3);

        let cases: Vec<(ShortHash, Vec<Candidate>, Resolved)> = vec![
            (
                seven.clone(),
                vec![],
                Resolved::Unresolved(UnresolvedReason::NotFound),
            ),
            (
                seven.clone(),
                vec![Candidate::Commit(c.clone())],
                Resolved::One(c.clone()),
            ),
            (
                full,
                vec![Candidate::Commit(c.clone())],
                Resolved::One(c.clone()),
            ),
            (
                seven.clone(),
                vec![Candidate::Other(o.clone())],
                Resolved::Unresolved(UnresolvedReason::NotACommit(o)),
            ),
            (
                short("abcd"),
                vec![
                    Candidate::Commit(c1.clone()),
                    Candidate::Commit(c2.clone()),
                    Candidate::Other(o3.clone()),
                ],
                Resolved::Unresolved(UnresolvedReason::Several {
                    first: c1.as_object().clone(),
                    rest: NonEmpty::with_head(c2.as_object().clone(), vec![o3]),
                }),
            ),
            (
                seven,
                vec![Candidate::Commit(c.clone()), Candidate::Commit(c.clone())],
                Resolved::Unresolved(UnresolvedReason::Several {
                    first: c.as_object().clone(),
                    rest: NonEmpty::with_head(c.as_object().clone(), vec![]),
                }),
            ),
        ];
        assert_eq!(cases.len(), 6);
        for (index, (asked, candidates, expected)) in cases.into_iter().enumerate() {
            let lookup = HashLookup::new(asked, candidates).expect("candidates begin with it");
            assert_eq!(lookup.resolve(), expected, "case {index}");
        }
    }

    #[test]
    fn an_entry_reads_back_what_it_was_made_of() {
        let cases: Vec<(JournalEntry, CommitHash, EntryKind)> = vec![
            (
                amended(1, 2),
                commit(2),
                EntryKind::Amend {
                    replaced: commit(1),
                },
            ),
            (
                made(Some(1), 2),
                commit(2),
                EntryKind::Other {
                    old: Some(commit(1)),
                },
            ),
            (made(None, 1), commit(1), EntryKind::Other { old: None }),
            (
                checked_out(Some(1), 2),
                commit(2),
                EntryKind::Moved {
                    old: Some(commit(1)),
                },
            ),
        ];
        assert_eq!(cases.len(), 4);
        for (entry, new, kind) in cases {
            assert_eq!(entry.new_commit(), &new);
            assert_eq!(entry.kind(), &kind);
        }
    }

    #[test]
    fn an_entry_that_only_moved_head_is_not_equal_to_one_that_made_a_commit() {
        // The old and the new value are one commit, as after `checkout -b`.
        assert_ne!(checked_out(Some(2), 2), made(Some(2), 2));
    }
}
