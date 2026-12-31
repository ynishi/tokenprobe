//! Where Claude Code keeps the session records of this machine, found by the ids they are named for.
//!
//! ```text
//! <directory of Claude Code>/projects/<project>/<session>.jsonl
//!                                               <session>/subagents/agent-<id>.jsonl
//!                                               <session>/subagents/workflows/<run>/agent-<id>.jsonl
//!
//! a session ─> of() ──┐
//!                     ├─> each record: whose it is, its size and time, what it rests on beside its lines
//! every session ─ all()┘
//! ```
//!
//! - Only a session named by a UUID is looked for. Another name is one a person gave, and can say what
//!   the work is; and what came as the id of a session is checked before a path is made of it.
//! - A symlink is not followed below the directory of the projects.
//! - A record of a subagent that is named for an id that cannot be used is not read, and is counted.
//! - No path is in a reason that is given here.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, FileType, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tokenprobe_core::domain::words::{AgentId, Moment, SessionId};

use super::placement::{EXTENSION, Named, SUBAGENTS, WORKFLOWS, meta_in, stem_of};

/// The directory of the records, in that of Claude Code.
const PROJECTS: &str = "projects";
/// How long the text of a UUID is, with its hyphens.
const UUID_LENGTH: usize = 36;
/// The number for a subagent that has no meta file: a time no file was written at.
const NO_META: i64 = i64::MIN;

/// What a record rests on beside its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    /// Of a subagent: when its meta file was written; none when it has none.
    Meta(Option<Moment>),
    /// Of a session: how many records of subagents of workflows it has.
    Workflows(u64),
}

impl Beside {
    /// The same as a number, which a ledger keeps: it is only ever compared, so it is not to change.
    pub fn number(self) -> i64 {
        match self {
            Beside::Meta(written) => written.map_or(NO_META, |at| at.nanos()),
            Beside::Workflows(count) => count.cast_signed(),
        }
    }

    /// Whether the lines of the record are to be read from the first when this changed: they are read
    /// by the meta file. The records of workflows are looked at each time a session tells.
    pub fn is_what_lines_are_read_by(self) -> bool {
        matches!(self, Beside::Meta(_))
    }
}

/// A record that is there. It holds a path, so it is not written anywhere.
pub struct Record {
    /// The session.
    pub session: SessionId,
    /// The subagent; none for the session itself.
    pub agent: Option<AgentId>,
    /// Its size, in bytes.
    pub size: u64,
    /// When it was written last.
    pub modified: Moment,
    /// What it rests on beside its lines.
    pub beside: Beside,
    /// Where it is.
    pub path: PathBuf,
}

/// What was found, and why the rest could not be looked at. The reasons hold no path.
#[derive(Default)]
pub struct Looked {
    /// The records, in the order of whose they are.
    pub found: Vec<Record>,
    /// Why a directory or a record could not be looked at.
    pub refused: Vec<String>,
    /// How many records of subagents a session has that are named for an id that cannot be used. They
    /// are not read. A session that has none is not in it.
    pub unusable: BTreeMap<SessionId, u64>,
}

/// The records of a session and of its subagents, below the directory Claude Code keeps its settings
/// in, which need not be there. None when the id of the session is no UUID.
pub fn of(directory: &Path, session: &SessionId) -> Looked {
    let mut look = Look::default();
    if is_uuid(session.as_str()) {
        for project in look.directories(&directory.join(PROJECTS)) {
            look.session(&project, session);
        }
    }
    look.done()
}

/// The records of every session below that directory.
pub fn all(directory: &Path) -> Looked {
    let mut look = Look::default();
    for project in look.directories(&directory.join(PROJECTS)) {
        // One of a session whose own record is gone has records all the same.
        let named = |(name, _): &(OsString, FileType)| {
            let name = name.to_str()?;
            let name = stem_of(name).unwrap_or(name);
            is_uuid(name).then(|| SessionId::new(name).ok()).flatten()
        };
        let entries = look.entries(&project);
        let sessions: BTreeSet<SessionId> = entries.iter().filter_map(named).collect();
        for session in sessions {
            look.session(&project, &session);
        }
    }
    look.done()
}

/// Whether a text is a UUID as Claude Code writes one. It has no part of a path in it then.
fn is_uuid(text: &str) -> bool {
    text.len() == UUID_LENGTH && uuid::Uuid::try_parse(text).is_ok()
}

/// One look at the records.
#[derive(Default)]
struct Look {
    found: BTreeMap<(SessionId, Option<AgentId>), Record>,
    refused: Vec<String>,
    unusable: BTreeMap<SessionId, u64>,
}

impl Look {
    fn done(self) -> Looked {
        Looked {
            found: self.found.into_values().collect(),
            refused: self.refused,
            unusable: self.unusable,
        }
    }

    /// What is in a directory, by name; nothing when there is no such directory.
    fn entries(&mut self, dir: &Path) -> Vec<(OsString, FileType)> {
        let listed = || -> io::Result<Vec<(OsString, FileType)>> {
            let each = fs::read_dir(dir)?.map(|entry| {
                let entry = entry?;
                Ok((entry.file_name(), entry.file_type()?))
            });
            each.collect()
        };
        match listed() {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                self.refused.push(format!(
                    "a directory of session records cannot be listed: {error}"
                ));
                Vec::new()
            }
        }
    }

    /// The directories right in one.
    fn directories(&mut self, dir: &Path) -> Vec<PathBuf> {
        let entries = self.entries(dir).into_iter();
        entries
            .filter(|(_, kind)| kind.is_dir())
            .map(|(name, _)| dir.join(name))
            .collect()
    }

    /// The attributes of what is at a path, not of what a symlink there leads to; none when nothing is.
    fn attributes(&mut self, path: &Path) -> Option<Metadata> {
        match fs::symlink_metadata(path) {
            Ok(attributes) => Some(attributes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                self.refused
                    .push(format!("a session record cannot be looked at: {error}"));
                None
            }
        }
    }

    fn is_directory(&mut self, path: &Path) -> bool {
        self.attributes(path).is_some_and(|found| found.is_dir())
    }

    /// The records in one project of a session whose id is a UUID.
    fn session(&mut self, project: &Path, session: &SessionId) {
        let own = project.join(session.as_str());
        let subagents = own.join(SUBAGENTS);
        let mut of_workflows = 0;
        if self.is_directory(&own) && self.is_directory(&subagents) {
            self.agents(&subagents, session);
            let workflows = subagents.join(WORKFLOWS);
            if self.is_directory(&workflows) {
                for run in self.directories(&workflows) {
                    of_workflows += self.agents(&run, session);
                }
            }
        }
        let path = project.join(format!("{session}.{EXTENSION}"));
        self.record(session, None, path, Beside::Workflows(of_workflows));
    }

    /// The records of the subagents in a directory. How many there are.
    fn agents(&mut self, dir: &Path, session: &SessionId) -> u64 {
        let mut count = 0;
        for (name, kind) in self.entries(dir) {
            let agent = match Named::of(&name) {
                Named::Agent(agent) => agent,
                Named::Unusable => {
                    if kind.is_file() {
                        *self.unusable.entry(session.clone()).or_default() += 1;
                    }
                    continue;
                }
                Named::Other => continue,
            };
            count += 1;
            let meta = self.attributes(&meta_in(dir, agent.as_str()));
            let beside = match meta.map(|meta| meta.modified()).transpose() {
                Ok(written) => Beside::Meta(written.map(moment_of)),
                Err(error) => {
                    self.not_told(&error);
                    continue;
                }
            };
            self.record(session, Some(agent), dir.join(name), beside);
        }
        count
    }

    /// Takes in the record at a path, when there is one. Of two of one name the one that was written
    /// later counts.
    fn record(
        &mut self,
        session: &SessionId,
        agent: Option<AgentId>,
        path: PathBuf,
        beside: Beside,
    ) {
        let Some(attributes) = self.attributes(&path).filter(Metadata::is_file) else {
            return;
        };
        let modified = match attributes.modified() {
            Ok(at) => moment_of(at),
            Err(error) => return self.not_told(&error),
        };
        let of = (session.clone(), agent.clone());
        let is_later = |held: &Record| held.modified < modified;
        if self.found.get(&of).is_none_or(is_later) {
            let found = Record {
                session: session.clone(),
                agent,
                size: attributes.len(),
                modified,
                beside,
                path,
            };
            self.found.insert(of, found);
        }
    }

    fn not_told(&mut self, error: &io::Error) {
        self.refused.push(format!(
            "it cannot be told when a session record was written: {error}"
        ));
    }
}

/// A time of the file system. One that is too far off for a moment is the last or the first there is.
fn moment_of(at: SystemTime) -> Moment {
    let nanos = match at.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_nanos()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_nanos()).map_or(i64::MIN, |nanos| -nanos),
    };
    Moment::at(nanos)
}
