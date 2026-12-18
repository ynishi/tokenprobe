//! The stores of marks and of commit sightings, over the files of the ledger.
//!
//! A mark is named by the digest of its key, and a sighting by the digest of its
//! identity ([`SightingContent::identity`]); the first one of a name is a file
//! under `first/`, and a later one that differs is a file under `apart/<digest>/`
//! named by the digest of its own bytes. Both are written by [`write_once`], as
//! the facts are. The layout, the rules and an example of each file are in the
//! module doc of [`super`].
//!
//! ```text
//! put_mark / put_sighting   encode ─> first/<hh>/<digest>.json, once
//!                              AlreadyThere ─> read it back ─> Exists(first)
//! set_*_apart               first/<hh>/<digest>.json there? ─ no ─> NoFirst, nothing written
//!                              yes ─> apart/<digest>/<own digest>.json, once
//! mark(key)                 no entry ─> None | not a file ─> Unreadable | read, check name
//! sightings()               first/ and apart/ read and checked ─> each first with its later
//! ```
//!
//! Invariants:
//!
//! - A store decides nothing: it never compares two values and never says whether
//!   they are the same. Which file a value goes under follows from
//!   [`SightingContent::identity`] and [`CallKey`] alone, through one text and one
//!   digest of each, so an identified sighting and a mark of one call have one
//!   name whoever asks.
//! - Every write is under a temporary name that is new to it, and is not shared
//!   with another writer. The one thing that decides whether a document is
//!   already there is the last hard link, so a temporary file left by a crash
//!   never makes a later write report a document that was not written.
//! - The directories of marks and of sightings are made by the first write that
//!   needs them. Where they are not there, there is nothing to read.
//! - A file is read only under the name of what it holds: the digest of its key,
//!   of its identity, of its content, and for a later sighting the digest of the
//!   identity it is apart from. A stray entry is [`StoreError::Unreadable`],
//!   never skipped. A file that cannot be read, is under another name, or is a
//!   later sighting with no first one costs the one sighting it holds: it is
//!   returned beside the sightings as a damaged file, and the walk goes on
//!   (ADR-85). `mark` is asked for by name and never walked: a mark that cannot
//!   be read is still an error.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::app::ports::hook::{MarkStore, SightingRecord, SightingStore};
use crate::app::ports::{AdapterId, Found, PutOutcome, StoreError};
use crate::domain::link::sighting::{
    CallKey, CommitSighting, HeadMark, MarkField, SightingContent, SightingField, SightingIdentity,
};
use crate::domain::nonempty::NonEmpty;
use crate::domain::uncounted::{Damaged, DamagedFile};

use super::{
    DOCUMENT_SUFFIX, EntryKind, FileLedger, Level, Linked, Slot, hook_dto, io_at, list,
    not_of_the_ledger, sha256_hex, write_once,
};

/// The directory of the first document of each name.
const FIRST: &str = "first";

/// The directory of the later documents that differ from a first one.
const APART: &str = "apart";

/// What the text of an identity by call begins with, so that it cannot be the text
/// of an identity by content.
const BY_CALL: &str = "call\n";

/// What the text of an identity by content begins with.
const BY_CONTENT: &str = "content\n";

/// Which directory a document is in.
#[derive(Clone, Copy)]
enum Part {
    First,
    Apart,
}

impl MarkStore for FileLedger {
    fn put_mark(
        &self,
        mark: &HeadMark,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<HeadMark>, StoreError> {
        let digest = call_key_digest(mark.key());
        let slot = first_slot(&self.marks_root(), &digest);
        let bytes = hook_dto::encode_mark(mark, adapter)?;
        match write_once(&slot, &digest, &bytes, "mark file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => match self.mark(mark.key())? {
                Some(first) => Ok(PutOutcome::Exists(first)),
                None => Err(vanished(&slot.file)),
            },
        }
    }

    fn set_mark_apart(
        &self,
        mark: &HeadMark,
        adapter: &AdapterId,
        fields: &NonEmpty<MarkField>,
    ) -> Result<(), StoreError> {
        let owner = call_key_digest(mark.key());
        let root = self.marks_root();
        require_first(&first_slot(&root, &owner))?;
        let own = sha256_hex(hook_dto::marks_bytes(mark)?);
        let bytes = hook_dto::encode_mark_apart(mark, adapter, fields)?;
        let slot = apart_slot(&root, &owner, &own);
        write_once(&slot, &own, &bytes, "mark file set apart")?;
        Ok(())
    }

    fn mark(&self, key: &CallKey) -> Result<Option<HeadMark>, StoreError> {
        let slot = first_slot(&self.marks_root(), &call_key_digest(key));
        if !is_present(&slot.file)? {
            return Ok(None);
        }
        self.read_mark_file(&slot.file).map(Some)
    }
}

impl SightingStore for FileLedger {
    fn put_sighting(
        &self,
        sighting: &CommitSighting,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<CommitSighting>, StoreError> {
        let digest = identity_digest(sighting.content())?;
        let slot = first_slot(&self.sightings_root(), &digest);
        let bytes = hook_dto::encode_sighting(sighting, adapter)?;
        match write_once(&slot, &digest, &bytes, "sighting file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => {
                if !is_present(&slot.file)? {
                    return Err(vanished(&slot.file));
                }
                let (_, first) = self.read_first_sighting(&slot.file)?;
                Ok(PutOutcome::Exists(first))
            }
        }
    }

    fn set_sighting_apart(
        &self,
        sighting: &CommitSighting,
        adapter: &AdapterId,
        fields: &NonEmpty<SightingField>,
    ) -> Result<(), StoreError> {
        let owner = identity_digest(sighting.content())?;
        let root = self.sightings_root();
        require_first(&first_slot(&root, &owner))?;
        let own = sha256_hex(hook_dto::content_bytes(sighting.content())?);
        let bytes = hook_dto::encode_sighting_apart(sighting, adapter, fields)?;
        let slot = apart_slot(&root, &owner, &own);
        write_once(&slot, &own, &bytes, "sighting file set apart")?;
        Ok(())
    }

    fn sightings(&self) -> Result<Found<SightingRecord>, StoreError> {
        let mut firsts: Vec<(String, CommitSighting)> = Vec::new();
        let mut laters: BTreeMap<String, Vec<(PathBuf, CommitSighting)>> = BTreeMap::new();
        let mut damaged = Damaged::default();
        for (part, path) in documents(&self.sightings_root())? {
            match part {
                Part::First => {
                    let read = self.read_first_sighting(&path);
                    firsts.extend(self.kept(read, &path, &mut damaged));
                }
                Part::Apart => {
                    let read = self.read_apart_sighting(&path);
                    if let Some((owner, sighting)) = self.kept(read, &path, &mut damaged) {
                        laters.entry(owner).or_default().push((path, sighting));
                    }
                }
            }
        }
        let mut records = Vec::with_capacity(firsts.len());
        for (digest, first) in firsts {
            let later = match laters.remove(&digest) {
                Some(items) => items.into_iter().map(|(_, sighting)| sighting).collect(),
                None => Vec::new(),
            };
            records.push(SightingRecord::new(first, later));
        }
        // What is left has an identity that no first sighting holds: each is a
        // file that cannot be taken in, and costs the one sighting it holds.
        for (path, _) in laters.into_values().flatten() {
            damaged.push(DamagedFile::new(
                self.relative(&path),
                "no first sighting is kept under the identity this one holds".to_owned(),
            ));
        }
        Ok(Found::new(records, damaged))
    }
}

impl FileLedger {
    /// Reads the mark file at `path` and checks that it is under its key's name.
    fn read_mark_file(&self, path: &Path) -> Result<HeadMark, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a mark file", path))?;
        let mark = hook_dto::decode_mark(&bytes, &location)?;
        let slot = first_slot(&self.marks_root(), &call_key_digest(mark.key()));
        if slot.file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the key it holds".to_owned(),
            });
        }
        Ok(mark)
    }

    /// Reads the first sighting at `path`, checks that it is under its identity's
    /// name, and returns it with the digest of its identity.
    fn read_first_sighting(&self, path: &Path) -> Result<(String, CommitSighting), StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a sighting file", path))?;
        let sighting = hook_dto::decode_sighting(&bytes, &location)?;
        let digest = identity_digest(sighting.content())?;
        if first_slot(&self.sightings_root(), &digest).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the identity it holds".to_owned(),
            });
        }
        Ok((digest, sighting))
    }

    /// Reads the later sighting at `path`, checks that it is under the identity
    /// and the content it holds, and returns it with the digest of its identity.
    fn read_apart_sighting(&self, path: &Path) -> Result<(String, CommitSighting), StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a sighting file set apart", path))?;
        let sighting = hook_dto::decode_sighting_apart(&bytes, &location)?;
        let owner = identity_digest(sighting.content())?;
        let own = sha256_hex(hook_dto::content_bytes(sighting.content())?);
        if apart_slot(&self.sightings_root(), &owner, &own).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the identity and the content it holds".to_owned(),
            });
        }
        Ok((owner, sighting))
    }
}

/// The one text a key is named by: the session and the id of the tool call, one
/// to a line. An id has no control character, so neither holds the line break.
fn key_text(key: &CallKey) -> String {
    format!("{}\n{}", key.session().as_str(), key.call().as_str())
}

/// The digest that names the mark of `key`: a name and nothing more.
fn call_key_digest(key: &CallKey) -> String {
    sha256_hex(key_text(key))
}

/// The digest that names the sightings of one identity, the first one and the
/// later ones: a name and nothing more. The identity is `content`'s alone
/// ([`SightingContent::identity`]); this only turns it into a text.
fn identity_digest(content: &SightingContent) -> Result<String, StoreError> {
    match content.identity() {
        SightingIdentity::ByCall(key) => Ok(sha256_hex(format!("{BY_CALL}{}", key_text(&key)))),
        SightingIdentity::ByContent(content) => {
            let bytes = hook_dto::content_bytes(content)?;
            let named = [BY_CONTENT.as_bytes(), bytes.as_slice()].concat();
            Ok(sha256_hex(named))
        }
    }
}

/// Where the first document of `digest` goes under `root`.
fn first_slot(root: &Path, digest: &str) -> Slot {
    let prefix: String = digest.chars().take(2).collect();
    let dir = root.join(FIRST).join(prefix);
    let file = dir.join(format!("{digest}{DOCUMENT_SUFFIX}"));
    Slot { dir, file }
}

/// Where the later document `own` of the first document `owner` goes under
/// `root`.
fn apart_slot(root: &Path, owner: &str, own: &str) -> Slot {
    let dir = root.join(APART).join(owner);
    let file = dir.join(format!("{own}{DOCUMENT_SUFFIX}"));
    Slot { dir, file }
}

/// Whether a document is under the name of `path`: `false` when nothing is, and
/// an error when what is there is not a file of the ledger. The one look at a
/// name, shared by `mark`, by the check before a document is set apart and by
/// the look for the file of a sender's key.
pub(super) fn is_present(path: &Path) -> Result<bool, StoreError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(not_of_the_ledger(path)),
        // Nothing is under the name: an answer, not a failure.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        // A file is where a directory of the layout should be.
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => Err(not_of_the_ledger(path)),
        Err(error) => Err(io_at("looking for a file of the ledger", path)(error)),
    }
}

/// Refuses to set a document apart from a first one that is not there: nothing
/// is written.
fn require_first(first: &Slot) -> Result<(), StoreError> {
    if is_present(&first.file)? {
        Ok(())
    } else {
        Err(StoreError::NoFirst {
            location: first.file.display().to_string(),
        })
    }
}

/// The error for a document that was there when its name was found taken and is
/// not now: something outside the ledger removed it.
fn vanished(path: &Path) -> StoreError {
    StoreError::Unreadable {
        location: path.display().to_string(),
        reason: "the file was there when its name was found taken, and is gone".to_owned(),
    }
}

/// The documents under `root`, each with the directory it is in: first the
/// documents of `apart/`, then those of `first/`, each by name. A directory other
/// than the two, and any entry the layout does not allow, is an error; a
/// temporary file is skipped. No `root` is no document: nothing was written yet.
fn documents(root: &Path) -> Result<Vec<(Part, PathBuf)>, StoreError> {
    let mut found = Vec::new();
    for directory in list(root, Level::Directories)? {
        let part = match directory.path.file_name().and_then(|name| name.to_str()) {
            Some(FIRST) => Part::First,
            Some(APART) => Part::Apart,
            _ => return Err(not_of_the_ledger(&directory.path)),
        };
        for group in list(&directory.path, Level::Directories)? {
            for entry in list(&group.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    found.push((part, entry.path));
                }
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{SessionId, ToolCallId};
    use crate::domain::link::sighting::{CallEnd, CallSpan, SightedCall};
    use crate::domain::observation::{SeenPlace, SeenRun};

    fn key(session: &str, call: &str) -> CallKey {
        CallKey::new(
            SessionId::try_from(session).expect("valid"),
            ToolCallId::try_from(call).expect("valid"),
        )
    }

    fn content(call: SightedCall) -> SightingContent {
        let session = SessionId::try_from("sess_01").expect("valid");
        SightingContent::new(SeenRun::new(session, SeenPlace::Main), call)
    }

    #[test]
    fn a_key_is_one_text_of_two_lines_and_a_digest_of_it() {
        let named = key("sess_01", "toolu_01");
        assert_eq!(key_text(&named), "sess_01\ntoolu_01");
        assert_eq!(call_key_digest(&named), sha256_hex("sess_01\ntoolu_01"));
        // The same two ids in another order are another key.
        assert_ne!(
            call_key_digest(&named),
            call_key_digest(&key("toolu_01", "sess_01"))
        );
    }

    #[test]
    fn an_identity_by_call_is_the_digest_of_call_and_the_key_text() {
        let identified = content(SightedCall::Identified {
            id: ToolCallId::try_from("toolu_01").expect("valid"),
            end: CallEnd::Failed,
            span: CallSpan::NoMark,
        });
        assert_eq!(
            identity_digest(&identified).expect("a digest"),
            sha256_hex("call\nsess_01\ntoolu_01")
        );
    }

    #[test]
    fn an_identity_by_content_is_the_digest_of_content_and_the_bytes_of_the_content() {
        let unidentified = content(SightedCall::Unidentified {
            end: CallEnd::Failed,
        });
        let expected = concat!(
            "content\n",
            r#"{"run":{"session_id":"sess_01","place":{"kind":"main"}},"#,
            r#""call":{"unidentified":{"end":"failed"}}}"#,
        );
        assert_eq!(
            identity_digest(&unidentified).expect("a digest"),
            sha256_hex(expected)
        );
    }

    #[test]
    fn the_first_document_of_a_digest_is_under_the_two_characters_it_begins_with() {
        let slot = first_slot(Path::new("root"), "abcdef");
        assert_eq!(slot.dir, Path::new("root").join("first").join("ab"));
        assert_eq!(slot.file, slot.dir.join("abcdef.json"));
        let later = apart_slot(Path::new("root"), "abcdef", "012345");
        assert_eq!(later.dir, Path::new("root").join("apart").join("abcdef"));
        assert_eq!(later.file, later.dir.join("012345.json"));
    }
}
