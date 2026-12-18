//! The store of work marks and prompt stamps, over the files of the ledger.
//!
//! A work mark is named by the digest of its scope and of the mark it follows,
//! so under one name there can be one mark, and the marks of a scope are one
//! chain, as the labels of a session are. A prompt stamp is named by the digest
//! of its session and its prompt id, so a prompt has one stamp and a stamp
//! received again is the one kept. Both are written by [`write_once`], and both
//! are kinds of the ledger's format 2: the first write raises the marker of the
//! ledger before the file is made (see [`FileLedger::raise_format`]). The
//! layout, the rules and an example of each file are in the module doc of
//! [`super`].
//!
//! ```text
//! put_mark    key = digest("work mark\n<session|worktree>\n<scope>\n<the key it
//!                           follows, or first>")
//!             raise the marker, encode ─> work_marks/v1/<hh>/<key>.json, once
//!                AlreadyThere ─> read it back ─> Exists(kept)
//! marks()     work_marks/v1/ ─> each file read, and checked to be under the name
//!             its scope and the mark it follows give ─> every mark with its key
//! put_stamp   name = digest("stamp\n<session>\n<prompt id>")
//!             raise the marker, encode ─> stamps/v1/<hh>/<name>.json, once
//!                AlreadyThere ─> read it back ─> Exists(kept)
//! stamps()    stamps/v1/ ─> each file read, and checked to be under the name its
//!             session and prompt id give ─> every stamp
//! ```
//!
//! Invariants:
//!
//! - The store decides nothing: it never compares two marks or two stamps, and
//!   it does not say whether the marks make one chain
//!   ([`WorkMarks::new`](crate::domain::work::WorkMarks::new) does).
//! - Nothing is written, the marker included, before the marker is at the format
//!   of the kind; when it cannot be raised the put fails and no file is made.
//! - A file is read only under the name of what it holds. A stray entry is
//!   [`StoreError::Unreadable`], never skipped; a file that cannot be read or is
//!   under another name is returned beside the values as a damaged file and the
//!   walk goes on (ADR-85); a temporary file is skipped. A ledger of format 1 has
//!   neither directory, and no mark and no stamp.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::app::ports::work::WorkStore;
use crate::app::ports::{AdapterId, Found, PutOutcome, StoreError};
use crate::domain::hex::lower_hex;
use crate::domain::prompt::PromptRef;
use crate::domain::uncounted::Damaged;
use crate::domain::work::{CheckedMark, KeptWorkMark, PromptStamp, WorkMarkKey, WorkScope};

use super::dto::Kind;
use super::{
    DOCUMENT_SUFFIX, EntryKind, FileLedger, Level, Linked, Slot, io_at, list, work_dto, write_once,
};

/// What the text of the name of a work mark begins with, so that it cannot be
/// the text of the name of anything else.
const MARK_PREFIX: &str = "work mark\n";

/// What the text of the name of a stamp begins with.
const STAMP_PREFIX: &str = "stamp\n";

/// What the text says for the mark that has none to follow.
const FIRST: &str = "first";

impl WorkStore for FileLedger {
    fn put_mark(
        &self,
        mark: &CheckedMark,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptWorkMark>, StoreError> {
        let held = mark.mark();
        let key = mark_key(held.scope(), held.after());
        let slot = self.work_mark_slot(&key);
        let bytes = work_dto::encode_mark(held, adapter)?;
        self.raise_format(Kind::WorkMarks.format())?;
        match write_once(&slot, &key.to_hex(), &bytes, "work mark file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_work_mark_file(&slot.file)?)),
        }
    }

    fn marks(&self) -> Result<Found<KeptWorkMark>, StoreError> {
        // Nothing written yet is no directory, and no mark.
        let mut found = Vec::new();
        let mut damaged = Damaged::default();
        for directory in list(&self.work_marks_root(), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    let read = self.read_work_mark_file(&entry.path);
                    found.extend(self.kept(read, &entry.path, &mut damaged));
                }
            }
        }
        Ok(Found::new(found, damaged))
    }

    fn mark_location(&self, key: &WorkMarkKey) -> String {
        self.relative(&self.work_mark_slot(key).file)
    }

    fn put_stamp(
        &self,
        stamp: &PromptStamp,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<PromptStamp>, StoreError> {
        let name = stamp_name(stamp.prompt());
        let slot = self.stamp_slot(&name);
        let bytes = work_dto::encode_stamp(stamp, adapter)?;
        self.raise_format(Kind::Stamps.format())?;
        match write_once(&slot, &name, &bytes, "prompt stamp file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_stamp_file(&slot.file)?)),
        }
    }

    fn stamps(&self) -> Result<Found<PromptStamp>, StoreError> {
        // Nothing written yet is no directory, and no stamp.
        let mut found = Vec::new();
        let mut damaged = Damaged::default();
        for directory in list(&self.stamps_root(), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    let read = self.read_stamp_file(&entry.path);
                    found.extend(self.kept(read, &entry.path, &mut damaged));
                }
            }
        }
        Ok(Found::new(found, damaged))
    }
}

impl FileLedger {
    fn work_marks_root(&self) -> PathBuf {
        self.root.join("work_marks").join("v1")
    }

    fn stamps_root(&self) -> PathBuf {
        self.root.join("stamps").join("v1")
    }

    /// Where the work mark named `key` goes.
    fn work_mark_slot(&self, key: &WorkMarkKey) -> Slot {
        slot_under(&self.work_marks_root(), &key.to_hex())
    }

    /// Where the stamp named `name` goes.
    fn stamp_slot(&self, name: &str) -> Slot {
        slot_under(&self.stamps_root(), name)
    }

    /// Reads the work mark file at `path` and checks that it is under the name
    /// its scope and the mark it follows give.
    fn read_work_mark_file(&self, path: &Path) -> Result<KeptWorkMark, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a work mark file", path))?;
        let mark = work_dto::decode_mark(&bytes, &location)?;
        let key = mark_key(mark.scope(), mark.after());
        if self.work_mark_slot(&key).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the scope and the mark it follows \
                         that it holds"
                    .to_owned(),
            });
        }
        Ok(KeptWorkMark::new(key, mark))
    }

    /// Reads the stamp file at `path` and checks that it is under the name its
    /// session and prompt id give.
    fn read_stamp_file(&self, path: &Path) -> Result<PromptStamp, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a prompt stamp file", path))?;
        let stamp = work_dto::decode_stamp(&bytes, &location)?;
        if self.stamp_slot(&stamp_name(stamp.prompt())).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the session and the prompt id \
                         that it holds"
                    .to_owned(),
            });
        }
        Ok(stamp)
    }
}

/// The slot of the file named `name` below `root`: in the directory of its first
/// two characters.
pub(super) fn slot_under(root: &Path, name: &str) -> Slot {
    let prefix: String = name.chars().take(2).collect();
    let dir = root.join(prefix);
    let file = dir.join(format!("{name}{DOCUMENT_SUFFIX}"));
    Slot { dir, file }
}

/// The one text a work mark is named by: the kind of its scope, the scope and
/// the mark it follows, one to a line. An id has no line break and a digest has
/// none, so the text cannot be read two ways.
fn mark_name_text(scope: &WorkScope, after: Option<&WorkMarkKey>) -> String {
    let (kind, of) = match scope {
        WorkScope::Session(session) => ("session", session.as_str().to_owned()),
        WorkScope::Worktree(worktree) => ("worktree", worktree.to_hex()),
    };
    let follows = match after {
        None => FIRST.to_owned(),
        Some(key) => key.to_hex(),
    };
    format!("{MARK_PREFIX}{kind}\n{of}\n{follows}")
}

/// The key that names a mark of `scope` that follows `after`: a name and nothing
/// more.
fn mark_key(scope: &WorkScope, after: Option<&WorkMarkKey>) -> WorkMarkKey {
    let digest: [u8; 32] = Sha256::digest(mark_name_text(scope, after).as_bytes()).into();
    WorkMarkKey::from_sha256(&digest)
}

/// The name of the stamp of `prompt`: the lowercase hexadecimal SHA-256 of its
/// session id and its prompt id, one to a line after the prefix.
fn stamp_name(prompt: &PromptRef) -> String {
    let text = format!(
        "{STAMP_PREFIX}{}\n{}",
        prompt.session().as_str(),
        prompt.prompt().as_str()
    );
    lower_hex(&Sha256::digest(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::SessionId;
    use crate::domain::work::WorktreeRef;

    fn session() -> SessionId {
        SessionId::try_from("sess_01").expect("valid")
    }

    #[test]
    fn a_mark_is_named_by_its_scope_and_what_it_follows() {
        let scope = WorkScope::Session(session());
        assert_eq!(
            mark_name_text(&scope, None),
            "work mark\nsession\nsess_01\nfirst"
        );
        let key = WorkMarkKey::from_sha256(&[0xcd; 32]);
        assert_eq!(
            mark_name_text(&scope, Some(&key)),
            format!("work mark\nsession\nsess_01\n{}", "cd".repeat(32))
        );
        let tree = WorkScope::Worktree(WorktreeRef::from_sha256(&[0xef; 32]));
        assert_eq!(
            mark_name_text(&tree, None),
            format!("work mark\nworktree\n{}\nfirst", "ef".repeat(32))
        );
        assert_ne!(mark_key(&scope, None), mark_key(&scope, Some(&key)));
        assert_ne!(mark_key(&scope, None), mark_key(&tree, None));
    }
}
