//! What a record or a delivery told, and which files are records.
//!
//! ```text
//! a path ─> list() ─> the `.jsonl` files, in sorted path order      a symlink is not followed; what a
//!                                                                   file manager leaves, and what the
//!                                                                   caller passes over, are left out
//! the lines of a record ─> its adapter ─> Read ─> AsRead: counts, which add up
//! the events of a delivery ─> its adapter ─> Decoded
//! ```
//!
//! What is counted beyond the counts that every record is read into, its adapter words itself
//! ([`Counted`]). Some of those counts are made by one agent alone.
//!
//! # Errors
//!
//! - `NotATranscript`: the path is neither a `.jsonl` file nor a directory, or does not exist. Give a
//!   record file, or a directory that holds them.
//! - `Io`: the operating system refused the path or the file. Fix the cause and run again. A directory
//!   below the path that cannot be listed is no error: it is named with the reason ([`Listed`]), and
//!   the rest is read. A file that was listed and is gone when it is read is counted ([`Read::gone`]).
//!
//! A line that cannot be read is no error: it is an unread input, kept by the digest and the size of its
//! bytes without the line break, and [`Read::unread_at`] says where it is.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tokenprobe_core::app::intake::Told;

/// The extension of the name of a record.
pub(crate) const EXTENSION: &str = "jsonl";

/// What the events of a delivery told.
#[derive(Debug, Default)]
pub struct Decoded {
    /// For the use case that takes it in.
    pub told: Told,
    /// The values that could not be used. What held one is told without it.
    pub unused: Unused,
    /// Records of the kind that carries a call, without what identifies it.
    pub without_id: u64,
    /// Tool results that did not name both a tool call and the call that asked for it.
    pub untied: u64,
}

/// Values that were there and could not be used, by kind. What held one was read all the same,
/// without it: its tokens are kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unused {
    /// The types of subagents, as their calls name them.
    pub agent_names: u64,
    /// The ids of subagents that a workflow started, as their records are named for them.
    pub agent_ids: u64,
    /// The addressees of messages to subagents.
    pub addressees: u64,
    /// Reported costs.
    pub costs: u64,
    /// What calls were for, as their events state it.
    pub purposes: u64,
    /// The ways from calls to their prompts, one for each call: a member of a record that only leads
    /// to the prompt, or the prompt id of an event.
    pub ways: u64,
    /// Commits a record says a tool call made, in a form that cannot be used.
    pub commits: u64,
    /// Names of branches, worktrees and repositories that are no word, and members for them of
    /// another type.
    pub sites: u64,
    /// Names of skills that are no word, and members for them of another type: of a response, and of
    /// a tool call that loads one.
    pub skills: u64,
}

impl Unused {
    /// Adds the counts of `other`.
    pub fn add(&mut self, other: Unused) {
        let Unused {
            agent_names,
            agent_ids,
            addressees,
            costs,
            purposes,
            ways,
            commits,
            sites,
            skills,
        } = other;
        for (count, more) in [
            (&mut self.agent_names, agent_names),
            (&mut self.agent_ids, agent_ids),
            (&mut self.addressees, addressees),
            (&mut self.costs, costs),
            (&mut self.purposes, purposes),
            (&mut self.ways, ways),
            (&mut self.commits, commits),
            (&mut self.sites, sites),
            (&mut self.skills, skills),
        ] {
            *count = count.saturating_add(more);
        }
    }
}

// ---- which files ----------------------------------------------------------

/// Why a source could not be read.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// The operating system refused a step.
    #[error("{context}: {source}")]
    Io {
        /// Which step on which file failed.
        context: String,
        /// Why the operating system refused.
        #[source]
        source: io::Error,
    },
    /// The path given is not something that is read.
    #[error("not a transcript: {0}")]
    NotATranscript(&'static str),
}

impl SourceError {
    /// The operating system refused this step on this file.
    pub fn io(what: &str, path: &Path, source: io::Error) -> SourceError {
        SourceError::Io {
            context: format!("{what} ({})", path.display()),
            source,
        }
    }
}

/// A file or a directory that could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unopened {
    /// The file or the directory.
    pub path: PathBuf,
    /// Why the operating system refused.
    pub reason: String,
}

impl Unopened {
    /// This file or directory, refused for this.
    pub(crate) fn new(path: &Path, error: &io::Error) -> Unopened {
        Unopened {
            path: path.to_path_buf(),
            reason: error.to_string(),
        }
    }
}

/// The records a path names.
#[derive(Debug, Default)]
pub struct Listed {
    /// The files, in sorted path order.
    pub files: Vec<PathBuf>,
    /// What below the path could not be listed.
    pub unopened: Vec<Unopened>,
}

/// The records a path names: one `.jsonl` file, or those of a directory searched recursively for
/// them. Below a directory, those `is_passed_over` names are no records.
pub fn list(path: &Path, is_passed_over: fn(&Path) -> bool) -> Result<Listed, SourceError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(SourceError::NotATranscript("the path does not exist"));
        }
        Err(error) => {
            return Err(SourceError::io(
                "reading the attributes of the path",
                path,
                error,
            ));
        }
    };
    let mut listed = Listed::default();
    if metadata.is_dir() {
        list_below(path, is_passed_over, &mut listed)
            .map_err(|error| SourceError::io("listing a directory of transcripts", path, error))?;
        listed.files.sort();
    } else if !metadata.is_file() {
        return Err(SourceError::NotATranscript(
            "the path is neither a file nor a directory",
        ));
    } else if is_jsonl(path) {
        listed.files.push(path.to_path_buf());
    } else {
        return Err(SourceError::NotATranscript(
            "the path is a file whose name does not end in .jsonl",
        ));
    }
    Ok(listed)
}

fn is_jsonl(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == EXTENSION)
}

/// Whether this is the name of what a file manager or an archive tool leaves in a directory: Finder's
/// note of how a folder is shown, the file written beside another for what the file system cannot
/// carry, and Explorer's cache of pictures.
fn is_system_file(name: &str) -> bool {
    name == ".DS_Store" || name == "Thumbs.db" || name.starts_with("._")
}

/// Adds the records below `dir`. A symlink is neither a file nor a directory here.
fn list_below(
    dir: &Path,
    is_passed_over: fn(&Path) -> bool,
    listed: &mut Listed,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(is_system_file) {
            continue;
        }
        let path = entry.path();
        let below = entry.file_type().and_then(|kind| {
            if kind.is_dir() {
                list_below(&path, is_passed_over, listed)?;
            } else if kind.is_file() && is_jsonl(&path) && !is_passed_over(&path) {
                listed.files.push(path.clone());
            }
            Ok(())
        });
        if let Err(error) = below {
            listed.unopened.push(Unopened::new(&path, &error));
        }
    }
    Ok(())
}

// ---- what a record tells --------------------------------------------------

/// A line that could not be read. The ledger does not keep where it is: a path names the user and the
/// place of the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadAt {
    /// The number of the line in its file.
    pub line: u64,
    /// Why it could not be read.
    pub why: String,
}

/// What one record told.
#[derive(Debug, Default)]
pub struct Read {
    /// For the use case that takes it in.
    pub told: Told,
    /// The lines that could not be read.
    pub unread_at: Vec<UnreadAt>,
    /// The file ends with a line that is still being written: who reads the file next reads it.
    pub unfinished: bool,
    /// The file was listed and is gone. There is nothing to read, and that is no error (ADR-132).
    pub gone: bool,
    /// Response lines with no request id or no usage, which are no call.
    pub without_id: u64,
    /// Lines that answer a request that failed, which are no call.
    pub error_responses: u64,
    /// Blocks of responses passed over, their form not known.
    pub blocks_passed_over: u64,
    /// Values that could not be used. What held one is told without it.
    pub unused: Unused,
    /// The directories of workflows that could not be listed: what started their subagents is not told.
    pub unopened: Vec<Unopened>,
    /// What the adapter of the record counts beyond the counts above; nothing where it counts no
    /// more.
    pub beside: Counted,
}

/// Counts an adapter words itself, each after what it is of, in the order it gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counted(Vec<(&'static str, u64)>);

impl Counted {
    /// These, in this order.
    pub fn of(each: Vec<(&'static str, u64)>) -> Counted {
        Counted(each)
    }

    /// Adds the counts of `other`: to that of the same words, and after the others where there is
    /// none.
    pub fn add(&mut self, other: &Counted) {
        for &(what, count) in &other.0 {
            match self.0.iter_mut().find(|(held, _)| *held == what) {
                Some((_, held)) => *held += count,
                None => self.0.push((what, count)),
            }
        }
    }

    /// Each count after what it is of.
    pub fn each(&self) -> impl Iterator<Item = (&'static str, u64)> {
        self.0.iter().copied()
    }
}

/// What records held beside what they told, in counts. An import and `listen` say the same of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AsRead {
    /// Lines that could not be read.
    pub unread: u64,
    /// The records whose last line was still being written.
    pub unfinished: u64,
    /// As [`Read::without_id`].
    pub without_id: u64,
    /// As [`Read::error_responses`].
    pub error_responses: u64,
    /// As [`Read::blocks_passed_over`].
    pub blocks_passed_over: u64,
    /// As [`Read::unused`].
    pub unused: Unused,
    /// As [`Read::beside`].
    pub beside: Counted,
}

impl AsRead {
    /// Of one record.
    pub fn of(read: &Read) -> AsRead {
        AsRead {
            unread: read.unread_at.len() as u64,
            unfinished: u64::from(read.unfinished),
            without_id: read.without_id,
            error_responses: read.error_responses,
            blocks_passed_over: read.blocks_passed_over,
            unused: read.unused,
            beside: read.beside.clone(),
        }
    }

    /// Adds the counts of `other`.
    pub fn add(&mut self, other: &AsRead) {
        let AsRead {
            unread,
            unfinished,
            without_id,
            error_responses,
            blocks_passed_over,
            unused,
            beside,
        } = other;
        self.unread += unread;
        self.unfinished += unfinished;
        self.without_id += without_id;
        self.error_responses += error_responses;
        self.blocks_passed_over += blocks_passed_over;
        self.unused.add(*unused);
        self.beside.add(beside);
    }

    /// The lines that are no call, each count after what it is of.
    pub fn no_calls(&self) -> [(&'static str, u64); 2] {
        [
            (
                "response lines without an id or a usage, no call",
                self.without_id,
            ),
            (
                "lines that answer a failed request, no call",
                self.error_responses,
            ),
        ]
    }

    /// What is not known or could not be used of the calls, each count after what it is of.
    pub fn left_out(&self) -> [(&'static str, u64); 8] {
        let Unused {
            agent_names,
            agent_ids,
            addressees,
            // An event alone tells these two.
            costs: _,
            purposes: _,
            ways,
            commits,
            sites,
            skills,
        } = self.unused;
        [
            (
                "blocks of responses passed over, their form not known",
                self.blocks_passed_over,
            ),
            ("subagent names that could not be used", agent_names),
            (
                "ids of subagents of workflows that could not be used",
                agent_ids,
            ),
            ("message addressees that could not be used", addressees),
            ("calls whose way to a prompt could not be used", ways),
            ("commits that could not be used", commits),
            (
                "names of branches and worktrees that could not be used",
                sites,
            ),
            ("names of skills that could not be used", skills),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_a_file_manager_are_no_records() {
        for name in [".DS_Store", "._ab", "._", "._session.jsonl", "Thumbs.db"] {
            assert!(is_system_file(name), "{name}");
        }
        for name in ["session.jsonl", ".tmp-ab", "DS_Store", "thumbs.db", "_x"] {
            assert!(!is_system_file(name), "{name}");
        }
    }

    #[test]
    fn counts_of_the_same_words_are_added_and_others_stand_after_them() {
        let mut all = Counted::default();
        assert_eq!(all.each().count(), 0);
        all.add(&Counted::of(vec![("one", 1), ("two", 0)]));
        all.add(&Counted::default());
        all.add(&Counted::of(vec![("three", 3), ("one", 4)]));
        let each: Vec<_> = all.each().collect();
        assert_eq!(each, [("one", 5), ("two", 0), ("three", 3)]);
    }
}
