//! The session records of this machine, found by the ids they are named for, and one that is read on
//! as it grows (ADR-182).
//!
//! ```text
//! <directory of Claude Code>/projects/<project>/<session>.jsonl
//!                                               <session>/subagents/agent-<id>.jsonl
//!                                               <session>/subagents/workflows/<run>/agent-<id>.jsonl
//!
//! a session ─> of() ──┐
//!                     ├─> each record: whose it is, how it stands ─> read_on() ─> all it tells
//! every session ─ all()┘                                               │
//!                                             the lines added since ───┤
//!                                  the first line again, when it is ───┘
//!                                  another file than the one read on
//! ```
//!
//! - Only a session named by a UUID is looked for. Another name is one a person gave, and can say what
//!   the work is; and what came as the id of a session is checked before a path is made of it.
//! - A symlink is not followed below the directory of the projects.
//! - A record of a subagent that is named for an id that cannot be used is not read, and is counted.
//! - No path is in a reason that is given here.
//! - What is told is always all the lines so far say, whether they were read on or again from the
//!   first: who asks need not know which it was.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File, FileType, Metadata};
use std::io::{self, BufReader, Read as _, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tokenprobe_core::domain::call::Unread;
use tokenprobe_core::domain::words::{AgentId, Moment, SessionId};

use super::placement::{EXTENSION, Named, NoMeta, SUBAGENTS, WORKFLOWS, meta_in, stem_of};
use super::{Piece, Read, Reading, next_piece};
use crate::adapters::claude_code::facts::UnreadBefore;
use crate::adapters::claude_code::repos::Repos;
use crate::adapters::claude_code::settings::file::{self, SettingsError};

/// The directory of the records, in that of Claude Code.
const PROJECTS: &str = "projects";
/// How many of the bytes before the place that is read on from are compared with those read there.
const TAIL: usize = 1024;
/// How long the text of a UUID is, with its hyphens.
const UUID_LENGTH: usize = 36;

/// Where Claude Code keeps the session records, or why that cannot be told.
pub fn records() -> Result<Records, SettingsError> {
    file::directory().map(Records::below)
}

/// Whose record it is. Ids alone.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Of {
    /// The session.
    pub session: SessionId,
    /// The subagent; none for the session itself.
    pub agent: Option<AgentId>,
}

/// How a record, and what it rests on beside its lines, stood when it was looked at. It is only ever
/// asked whether two are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// Its size, in bytes.
    pub size: u64,
    /// When it was written last.
    pub modified: Moment,
    /// What it rests on beside its lines.
    pub beside: Beside,
}

/// What a record rests on beside its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    /// Of a subagent: when its meta file was written; none when it has none.
    Meta(Option<Moment>),
    /// Of a session: how many records of subagents of workflows it has.
    Workflows(u64),
}

/// A record that is there. It holds a path, so it is not written anywhere.
pub struct Found {
    /// Whose it is.
    pub of: Of,
    /// How it stood.
    pub stamp: Stamp,
    path: PathBuf,
}

/// What was found, and why the rest could not be looked at. The reasons hold no path.
#[derive(Default)]
pub struct Looked {
    /// The records, in the order of whose they are.
    pub found: Vec<Found>,
    /// Why a directory or a record could not be looked at.
    pub refused: Vec<String>,
    /// How many records of subagents a session has that are named for an id that cannot be used. They
    /// are not read. A session that has none is not in it.
    pub unusable: BTreeMap<SessionId, u64>,
}

/// The session records below the directory of Claude Code.
#[derive(Clone, Debug)]
pub struct Records {
    projects: PathBuf,
}

impl Records {
    /// Those below this directory, which Claude Code keeps its settings in. It need not be there.
    pub fn below(directory: PathBuf) -> Records {
        Records {
            projects: directory.join(PROJECTS),
        }
    }

    /// The records of a session and of its subagents. None when its id is no UUID.
    pub fn of(&self, session: &SessionId) -> Looked {
        let mut look = Look::default();
        if is_uuid(session.as_str()) {
            for project in look.directories(&self.projects) {
                look.session(&project, session);
            }
        }
        look.done()
    }

    /// The records of every session.
    pub fn all(&self) -> Looked {
        let mut look = Look::default();
        for project in look.directories(&self.projects) {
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
}

/// Whether a text is a UUID as Claude Code writes one. It has no part of a path in it then.
fn is_uuid(text: &str) -> bool {
    text.len() == UUID_LENGTH && uuid::Uuid::try_parse(text).is_ok()
}

/// One look at the records.
#[derive(Default)]
struct Look {
    found: BTreeMap<Of, Found>,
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
        let of = Of {
            session: session.clone(),
            agent: None,
        };
        let path = project.join(format!("{session}.{EXTENSION}"));
        self.record(of, path, Beside::Workflows(of_workflows));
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
            let of = Of {
                session: session.clone(),
                agent: Some(agent),
            };
            self.record(of, dir.join(name), beside);
        }
        count
    }

    /// Takes in the record at a path, when there is one. Of two of one name the one that was written
    /// later counts.
    fn record(&mut self, of: Of, path: PathBuf, beside: Beside) {
        let Some(attributes) = self.attributes(&path).filter(Metadata::is_file) else {
            return;
        };
        let modified = match attributes.modified() {
            Ok(at) => moment_of(at),
            Err(error) => return self.not_told(&error),
        };
        let stamp = Stamp {
            size: attributes.len(),
            modified,
            beside,
        };
        let is_later = |held: &Found| held.stamp.modified < stamp.modified;
        if self.found.get(&of).is_none_or(is_later) {
            let found = Found {
                of: of.clone(),
                stamp,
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

/// A record that is read on as it grows.
#[derive(Default)]
pub struct Following {
    part: Option<Part>,
}

/// What came of reading on.
pub enum ReadOn {
    /// All the record says as it stood at the stamp it was found with.
    Told(Box<Read>),
    /// The meta file of the subagent is not there yet. No line was read.
    NoMeta,
    /// The record is there no more.
    Gone,
    /// It was to stop.
    Stopped,
}

impl Following {
    /// One of which nothing is read.
    pub fn begun() -> Following {
        Following::default()
    }

    /// Reads the lines added since, and tells all there are. `at` is the time it is read, `unread` what
    /// could not be read before; `go_on` is asked before each line. What was read stays when it fails
    /// or stops, and is not read again.
    pub fn read_on(
        &mut self,
        found: &Found,
        at: Moment,
        repos: &Repos,
        unread: &[Unread],
        go_on: &mut dyn FnMut() -> bool,
    ) -> io::Result<ReadOn> {
        if let Some(part) = &self.part
            && part.stands_at == Some(found.stamp)
        {
            return Ok(part.told());
        }
        let mut file = match File::open(&found.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.part = None;
                return Ok(ReadOn::Gone);
            }
            Err(error) => return Err(error),
        };
        let goes_on = match &self.part {
            Some(part) => part.goes_on_in(&mut file, found)?,
            None => false,
        };
        let part = match self.part.take().filter(|_| goes_on) {
            Some(part) => part,
            None => match Part::begun(found)? {
                Some(part) => part,
                None => return Ok(ReadOn::NoMeta),
            },
        };
        let part = self.part.insert(part);
        let before = UnreadBefore::of(unread);
        let is_read = part.read(&mut file, found.stamp, go_on, &mut |reading, line| {
            reading.line(line, at, repos, &before);
        })?;
        Ok(if is_read {
            part.told()
        } else {
            ReadOn::Stopped
        })
    }
}

/// The lines of a record that were read.
struct Part {
    reading: Reading,
    /// Up to which byte: right after the last line.
    until: u64,
    /// The last bytes before that.
    tail: Vec<u8>,
    /// What it rested on beside them when it was begun.
    beside: Beside,
    /// How the record stood when the last of its lines then was read; none while some are not.
    stands_at: Option<Stamp>,
    /// It ended with a line that was still being written.
    unfinished: bool,
}

impl Part {
    /// None of the lines yet. None at all when the meta file of the subagent is not there.
    fn begun(found: &Found) -> io::Result<Option<Part>> {
        let reading = Reading::of(&found.path);
        match reading.placement.no_meta() {
            Some(NoMeta::Missing) => return Ok(None),
            Some(NoMeta::Unopened(error)) => {
                return Err(io::Error::new(error.kind(), error.to_string()));
            }
            // Its lines say what is wrong with it, as at an import.
            Some(NoMeta::Form(_)) | None => {}
        }
        Ok(Some(Part {
            reading,
            until: 0,
            tail: Vec::new(),
            beside: found.stamp.beside,
            stands_at: None,
            unfinished: false,
        }))
    }

    /// Whether the file goes on from what was read. It does not when it was cut short or written anew,
    /// or when the meta file it is read by was.
    fn goes_on_in(&self, file: &mut File, found: &Found) -> io::Result<bool> {
        let is_by_another = match found.stamp.beside {
            Beside::Meta(_) => self.beside != found.stamp.beside,
            // The records of workflows are looked at each time it tells.
            Beside::Workflows(_) => false,
        };
        if is_by_another || found.stamp.size < self.until {
            return Ok(false);
        }
        let mut tail = vec![0; self.tail.len()];
        file.seek(SeekFrom::Start(self.until - tail.len() as u64))?;
        match file.read_exact(&mut tail) {
            Ok(()) => Ok(tail == self.tail),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Reads the lines that are left of the file as it stood. Whether all of them are read.
    fn read(
        &mut self,
        file: &mut File,
        stood: Stamp,
        go_on: &mut dyn FnMut() -> bool,
        take: &mut dyn FnMut(&mut Reading, &[u8]),
    ) -> io::Result<bool> {
        self.stands_at = None;
        file.seek(SeekFrom::Start(self.until))?;
        // What is written meanwhile is found at the next look, by another size.
        let left = stood.size.saturating_sub(self.until);
        let mut from = BufReader::new(file.take(left));
        let mut held = Vec::new();
        self.unfinished = loop {
            if !go_on() {
                return Ok(false);
            }
            match next_piece(&mut from, &mut held)? {
                Piece::Line(line) => take(&mut self.reading, line),
                Piece::Unfinished => break true,
                Piece::End => break false,
            }
            self.until += held.len() as u64;
            self.remember(&held);
        };
        self.stands_at = Some(stood);
        Ok(true)
    }

    /// Keeps the last bytes that were read.
    fn remember(&mut self, read: &[u8]) {
        let last = &read[read.len().saturating_sub(TAIL)..];
        self.tail.extend_from_slice(last);
        let more = self.tail.len().saturating_sub(TAIL);
        self.tail.drain(..more);
    }

    fn told(&self) -> ReadOn {
        ReadOn::Told(Box::new(Read {
            unfinished: self.unfinished,
            ..self.reading.told()
        }))
    }
}
