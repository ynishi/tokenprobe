//! The store of corrections, over the files of the ledger.
//!
//! A correction is named by the digest of its commit and of the correction it
//! follows, so under one name there can be one correction, and the corrections
//! of a commit are one chain (ADR-78). It is written by [`write_once`], as the
//! facts are. The layout, the rules and an example of each file are in the module
//! doc of [`super`].
//!
//! ```text
//! put_correction   key = digest("commit\n<commit>\n<the key it follows, or first>")
//!                  encode ─> corrections/v1/<hh>/<key>.json, once
//!                     AlreadyThere ─> read it back ─> Exists(kept)
//! corrections()    corrections/v1/ ─> each file read, and checked to be under the
//!                  name its commit and the correction it follows give
//!                  ─> every correction with its key
//! ```
//!
//! Invariants:
//!
//! - The store decides nothing: it never compares two corrections, and it does
//!   not say whether they make one chain ([`Corrections::new`] does). The name
//!   follows from the commit and the correction followed alone, through one text
//!   and one digest.
//! - Every write is under a temporary name that is new to it, so only the last
//!   hard link decides whether a correction is already there; the file system
//!   lets one of two writers of one name succeed.
//! - The directory of corrections is made by the first write that needs it.
//!   Where it is not there, there is no correction.
//! - A file is read only under the name of what it holds. A stray entry is
//!   [`StoreError::Unreadable`], never skipped; a file that cannot be read or is
//!   under another name is returned beside the corrections as a damaged file
//!   and the walk goes on (ADR-85); a temporary file is skipped.
//!
//! [`Corrections::new`]: crate::domain::link::correction::Corrections::new

use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::app::ports::{AdapterId, CorrectionStore, Found, PutOutcome, StoreError};
use crate::domain::commit::CommitHash;
use crate::domain::link::correction::{AdmittedCorrection, CorrectionKey, KeptCorrection};
use crate::domain::uncounted::Damaged;

use super::{
    DOCUMENT_SUFFIX, EntryKind, FileLedger, Level, Linked, Slot, correction_dto, io_at, list,
    write_once,
};

/// What the text of the name of a correction begins with, so that it cannot be
/// the text of the name of anything else.
const NAME_PREFIX: &str = "commit\n";

/// What the text says for the correction that has none to follow.
const FIRST: &str = "first";

impl CorrectionStore for FileLedger {
    fn put_correction(
        &self,
        correction: &AdmittedCorrection,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptCorrection>, StoreError> {
        let held = correction.correction();
        let key = key_of(held.commit(), held.after());
        let slot = self.correction_slot(&key);
        let bytes = correction_dto::encode_correction(held, adapter)?;
        match write_once(&slot, &key.to_hex(), &bytes, "correction file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_correction_file(&slot.file)?)),
        }
    }

    fn corrections(&self) -> Result<Found<KeptCorrection>, StoreError> {
        // Nothing written yet is no directory, and no correction.
        let mut found = Vec::new();
        let mut damaged = Damaged::default();
        for directory in list(&self.corrections_root(), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    let read = self.read_correction_file(&entry.path);
                    found.extend(self.kept(read, &entry.path, &mut damaged));
                }
            }
        }
        Ok(Found::new(found, damaged))
    }

    fn correction_location(&self, key: &CorrectionKey) -> String {
        self.relative(&self.correction_slot(key).file)
    }
}

impl FileLedger {
    fn corrections_root(&self) -> std::path::PathBuf {
        self.root.join("corrections").join("v1")
    }

    /// Where the correction named `key` goes.
    fn correction_slot(&self, key: &CorrectionKey) -> Slot {
        let name = key.to_hex();
        let prefix: String = name.chars().take(2).collect();
        let dir = self.corrections_root().join(prefix);
        let file = dir.join(format!("{name}{DOCUMENT_SUFFIX}"));
        Slot { dir, file }
    }

    /// Reads the correction file at `path` and checks that it is under the name
    /// its commit and the correction it follows give.
    fn read_correction_file(&self, path: &Path) -> Result<KeptCorrection, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a correction file", path))?;
        let correction = correction_dto::decode_correction(&bytes, &location)?;
        let key = key_of(correction.commit(), correction.after());
        if self.correction_slot(&key).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the commit and the correction it \
                         follows that it holds"
                    .to_owned(),
            });
        }
        Ok(KeptCorrection::new(key, correction))
    }
}

/// The one text a correction is named by: its commit and the correction it
/// follows, one to a line. A hash and a key have no line break, so the text
/// cannot be read two ways.
fn name_text(commit: &CommitHash, after: Option<&CorrectionKey>) -> String {
    match after {
        None => format!("{NAME_PREFIX}{}\n{FIRST}", commit.as_str()),
        Some(key) => format!("{NAME_PREFIX}{}\n{}", commit.as_str(), key.to_hex()),
    }
}

/// The key that names a correction of `commit` that follows `after`: a name and
/// nothing more.
fn key_of(commit: &CommitHash, after: Option<&CorrectionKey>) -> CorrectionKey {
    let digest: [u8; 32] = Sha256::digest(name_text(commit, after).as_bytes()).into();
    CorrectionKey::from_sha256(&digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::ObjectHash;

    fn commit() -> CommitHash {
        let object =
            ObjectHash::try_from("0123456789abcdef0123456789abcdef01234567").expect("a valid hash");
        CommitHash::from_object(object)
    }

    #[test]
    fn a_name_is_the_text_of_the_commit_and_what_it_follows_on_three_lines() {
        assert_eq!(
            name_text(&commit(), None),
            "commit\n0123456789abcdef0123456789abcdef01234567\nfirst"
        );
        let key = CorrectionKey::from_sha256(&[0xcd; 32]);
        assert_eq!(
            name_text(&commit(), Some(&key)),
            format!(
                "commit\n0123456789abcdef0123456789abcdef01234567\n{}",
                "cd".repeat(32)
            )
        );
    }

    #[test]
    fn the_key_of_a_correction_is_the_digest_of_its_text_and_depends_on_what_it_follows() {
        let key = CorrectionKey::from_sha256(&[0xcd; 32]);
        let first = key_of(&commit(), None);
        let later = key_of(&commit(), Some(&key));
        assert_ne!(first, later);
        assert_eq!(first, key_of(&commit(), None));
        let expected: [u8; 32] = Sha256::digest(name_text(&commit(), None).as_bytes()).into();
        assert_eq!(first, CorrectionKey::from_sha256(&expected));
    }
}
