//! The store of session labels, over the files of the ledger.
//!
//! A label is named by the digest of its session and of the label it follows,
//! so under one name there can be one label, and the labels of a session are
//! one chain, as the corrections of a commit are (ADR-78). It is written by
//! [`write_once`], as the facts are. The layout, the rules and an example of each
//! file are in the module doc of [`super`].
//!
//! ```text
//! put_label   key = digest("label\n<session>\n<the key it follows, or first>")
//!             encode ─> labels/v1/<hh>/<key>.json, once
//!                AlreadyThere ─> read it back ─> Exists(kept)
//! labels()    labels/v1/ ─> each file read, and checked to be under the name its
//!             session and the label it follows give ─> every label with its key
//! ```
//!
//! Invariants:
//!
//! - The store decides nothing: it never compares two labels, and it does not
//!   say whether they make one chain ([`Labels::new`] does). The name follows
//!   from the session and the label followed alone, through one text and one
//!   digest.
//! - A file is read only under the name of what it holds. A stray entry is
//!   [`StoreError::Unreadable`], never skipped; a file that cannot be read or is
//!   under another name is returned beside the labels as a damaged file and the
//!   walk goes on (ADR-85); a temporary file is skipped.
//!
//! [`Labels::new`]: crate::domain::label::Labels::new

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::app::ports::{AdapterId, Found, LabelStore, PutOutcome, StoreError};
use crate::domain::ids::SessionId;
use crate::domain::label::{AdmittedLabel, KeptLabel, LabelKey};
use crate::domain::uncounted::Damaged;

use super::{
    DOCUMENT_SUFFIX, EntryKind, FileLedger, Level, Linked, Slot, io_at, label_dto, list, write_once,
};

/// What the text of the name of a label begins with, so that it cannot be the
/// text of the name of anything else.
const NAME_PREFIX: &str = "label\n";

/// What the text says for the label that has none to follow.
const FIRST: &str = "first";

impl LabelStore for FileLedger {
    fn put_label(
        &self,
        label: &AdmittedLabel,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptLabel>, StoreError> {
        let held = label.label();
        let key = key_of(held.session(), held.after());
        let slot = self.label_slot(&key);
        let bytes = label_dto::encode_label(held, adapter)?;
        match write_once(&slot, &key.to_hex(), &bytes, "label file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_label_file(&slot.file)?)),
        }
    }

    fn labels(&self) -> Result<Found<KeptLabel>, StoreError> {
        // Nothing written yet is no directory, and no label.
        let mut found = Vec::new();
        let mut damaged = Damaged::default();
        for directory in list(&self.labels_root(), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    let read = self.read_label_file(&entry.path);
                    found.extend(self.kept(read, &entry.path, &mut damaged));
                }
            }
        }
        Ok(Found::new(found, damaged))
    }

    fn label_location(&self, key: &LabelKey) -> String {
        self.relative(&self.label_slot(key).file)
    }
}

impl FileLedger {
    fn labels_root(&self) -> PathBuf {
        self.root.join("labels").join("v1")
    }

    /// Where the label named `key` goes.
    fn label_slot(&self, key: &LabelKey) -> Slot {
        let name = key.to_hex();
        let prefix: String = name.chars().take(2).collect();
        let dir = self.labels_root().join(prefix);
        let file = dir.join(format!("{name}{DOCUMENT_SUFFIX}"));
        Slot { dir, file }
    }

    /// Reads the label file at `path` and checks that it is under the name its
    /// session and the label it follows give.
    fn read_label_file(&self, path: &Path) -> Result<KeptLabel, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a label file", path))?;
        let label = label_dto::decode_label(&bytes, &location)?;
        let key = key_of(label.session(), label.after());
        if self.label_slot(&key).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the session and the label it follows \
                         that it holds"
                    .to_owned(),
            });
        }
        Ok(KeptLabel::new(key, label))
    }
}

/// The one text a label is named by: its session and the label it follows, one
/// to a line. A session id has no line break (an id has no control character),
/// and a key has none, so the text cannot be read two ways.
fn name_text(session: &SessionId, after: Option<&LabelKey>) -> String {
    match after {
        None => format!("{NAME_PREFIX}{}\n{FIRST}", session.as_str()),
        Some(key) => format!("{NAME_PREFIX}{}\n{}", session.as_str(), key.to_hex()),
    }
}

/// The key that names a label of `session` that follows `after`: a name and
/// nothing more.
fn key_of(session: &SessionId, after: Option<&LabelKey>) -> LabelKey {
    let digest: [u8; 32] = Sha256::digest(name_text(session, after).as_bytes()).into();
    LabelKey::from_sha256(&digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> SessionId {
        SessionId::try_from("sess_01").expect("valid")
    }

    #[test]
    fn a_name_is_the_text_of_the_session_and_what_it_follows_on_three_lines() {
        assert_eq!(name_text(&session(), None), "label\nsess_01\nfirst");
        let key = LabelKey::from_sha256(&[0xcd; 32]);
        assert_eq!(
            name_text(&session(), Some(&key)),
            format!("label\nsess_01\n{}", "cd".repeat(32))
        );
    }

    #[test]
    fn the_key_of_a_label_is_the_digest_of_its_text_and_depends_on_what_it_follows() {
        let key = LabelKey::from_sha256(&[0xcd; 32]);
        let first = key_of(&session(), None);
        assert_ne!(first, key_of(&session(), Some(&key)));
        let expected: [u8; 32] = Sha256::digest(name_text(&session(), None).as_bytes()).into();
        assert_eq!(first, LabelKey::from_sha256(&expected));
    }
}
