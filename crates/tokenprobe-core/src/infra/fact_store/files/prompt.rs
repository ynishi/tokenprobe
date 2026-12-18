//! The store of prompt submissions, over the files of the ledger.
//!
//! A submission is named by the digest of its session and its prompt id, so
//! under one name there is one submission, and a submission received again is
//! the one kept. It is written by [`write_once`], as the facts are, and it is the
//! first kind of the ledger's format 2: the first write raises the marker of the
//! ledger before the file is made (see [`FileLedger::raise_format`]). The layout,
//! the rules and an example of the file are in the module doc of [`super`].
//!
//! ```text
//! put_submission   key = digest("<session>\n<prompt id>")
//!                  raise the marker to the format of the kind, under the lock
//!                  encode ─> prompts/v1/<hh>/<key>.json, once
//!                     AlreadyThere ─> read it back ─> Exists(kept)
//! submissions()    prompts/v1/ ─> each file read, and checked to be under the name
//!                  its session and prompt id give ─> every submission
//! ```
//!
//! Invariants:
//!
//! - The store decides nothing: it never compares two submissions
//!   ([`PromptSubmission::compare`] does, in the use case), and the name follows
//!   from the session and the prompt id alone, through one text and one digest.
//! - Nothing is written, the marker included, before the marker is at the format
//!   of the kind; when it cannot be raised the put fails and no file is made.
//! - A file is read only under the name of what it holds. A stray entry is
//!   [`StoreError::Unreadable`], never skipped; a file that cannot be read or is
//!   under another name is returned beside the submissions as a damaged file and
//!   the walk goes on (ADR-85); a temporary file is skipped. A ledger of format 1
//!   has no `prompts/` and no submission.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::app::ports::{AdapterId, Found, PutOutcome, StoreError, SubmissionStore};
use crate::domain::hex::lower_hex;
use crate::domain::prompt::{PromptRef, PromptSubmission};
use crate::domain::uncounted::Damaged;

use super::dto::Kind;
use super::{
    DOCUMENT_SUFFIX, EntryKind, FileLedger, Level, Linked, Slot, io_at, list, prompt_dto,
    write_once,
};

impl SubmissionStore for FileLedger {
    fn put_submission(
        &self,
        submission: &PromptSubmission,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<PromptSubmission>, StoreError> {
        let name = name_of(submission.prompt());
        let slot = self.submission_slot(&name);
        let bytes = prompt_dto::encode_submission(submission, adapter)?;
        // The marker is raised before the file is made, so that a build which
        // cannot read this kind refuses the ledger instead of reading it short.
        self.raise_format(Kind::Prompts.format())?;
        match write_once(&slot, &name, &bytes, "prompt submission file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_submission_file(&slot.file)?)),
        }
    }

    fn submissions(&self) -> Result<Found<PromptSubmission>, StoreError> {
        // Nothing written yet is no directory, and no submission.
        let mut found = Vec::new();
        let mut damaged = Damaged::default();
        for directory in list(&self.prompts_root(), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    let read = self.read_submission_file(&entry.path);
                    found.extend(self.kept(read, &entry.path, &mut damaged));
                }
            }
        }
        Ok(Found::new(found, damaged))
    }
}

impl FileLedger {
    fn prompts_root(&self) -> PathBuf {
        self.root.join("prompts").join("v1")
    }

    /// Where the submission named `name` goes.
    fn submission_slot(&self, name: &str) -> Slot {
        let prefix: String = name.chars().take(2).collect();
        let dir = self.prompts_root().join(prefix);
        let file = dir.join(format!("{name}{DOCUMENT_SUFFIX}"));
        Slot { dir, file }
    }

    /// Reads the submission file at `path` and checks that it is under the name
    /// its session and prompt id give.
    fn read_submission_file(&self, path: &Path) -> Result<PromptSubmission, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a prompt submission file", path))?;
        let submission = prompt_dto::decode_submission(&bytes, &location)?;
        if self.submission_slot(&name_of(submission.prompt())).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the session and the prompt id \
                         that it holds"
                    .to_owned(),
            });
        }
        Ok(submission)
    }
}

/// The text a submission is named by: its session id, a line break and its
/// prompt id. An id has no control character, so the text cannot be read two
/// ways.
fn name_text(prompt: &PromptRef) -> String {
    let session = prompt.session().as_str();
    let id = prompt.prompt().as_str();
    format!("{session}\n{id}")
}

/// The name of a submission: the lowercase hexadecimal SHA-256 of its text, a
/// name and nothing more.
fn name_of(prompt: &PromptRef) -> String {
    lower_hex(&Sha256::digest(name_text(prompt).as_bytes()))
}
