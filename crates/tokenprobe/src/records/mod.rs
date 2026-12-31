//! The session records of this machine: files of JSON lines that grow. One is read whole, as `import`
//! reads it, or read on as it grows, as `listen` does (ADR-182).
//!
//! ```text
//! a session ─> of() ──┐
//!                     ├─> each record: whose it is, how it stands ─> read_on() ─> all it tells
//! every session ─ all()┘                                               │
//!                                             the lines added since ───┤
//!                                  the first line again, when it is ───┘
//!                                  another file than the one read on
//! a file ─> read_file() ─> all it tells
//! ```
//!
//! Where the records of an agent are, how they are named, what its lines say and what a record rests
//! on beside them is asked of [`Agent`]. Here is what rests on a file growing alone.
//!
//! | module | holds |
//! |---|---|
//! | `follow` | a record that is read on, and whether one is to be read |
//! | `lines` | what stands next in a file, and how far it was read |
//!
//! - What is told is always all the lines so far say, whether they were read on or again from the
//!   first: who asks need not know which it was.
//! - A [`Found`] holds the path of its record, and gives it to no one outside of this module.

mod follow;
mod lines;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};

use tokenprobe_core::domain::words::{AgentId, Moment, SessionId};

pub use self::follow::{Following, ReadOn, Why, is_to_read};
use self::lines::{Piece, next_piece};
use crate::adapters::{self, Agent, Read, Repos, SettingsError, SourceError, UnreadBefore};

/// Whose record it is. Ids alone.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Of {
    /// The agent that writes it.
    pub agent: Agent,
    /// The session.
    pub session: SessionId,
    /// The run of a subagent; none for the session itself.
    pub run: Option<AgentId>,
}

/// How a record, and what it rests on beside its lines, stood when it was looked at. It is only ever
/// asked whether two are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// Its size, in bytes.
    pub size: u64,
    /// When it was written last.
    pub modified: Moment,
    /// What it rests on beside its lines, as a number: its adapter says what it stands for.
    pub beside: i64,
}

/// A record that is there. It holds a path, so it is not written anywhere.
pub struct Found {
    /// Whose it is.
    pub of: Of,
    /// How it stood.
    pub stamp: Stamp,
    path: PathBuf,
    /// The lines are read from the first when what is beside them changed.
    is_read_by_beside: bool,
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

impl Looked {
    /// What an adapter found of the records of `agent`.
    fn of_an_adapter(agent: Agent, looked: adapters::Looked) -> Looked {
        let found = looked.found.into_iter().map(|record| Found {
            of: Of {
                agent,
                session: record.session,
                run: record.agent,
            },
            stamp: Stamp {
                size: record.size,
                modified: record.modified,
                beside: record.beside.number(),
            },
            path: record.path,
            is_read_by_beside: record.beside.is_what_lines_are_read_by(),
        });
        Looked {
            found: found.collect(),
            refused: looked.refused,
            unusable: looked.unusable,
        }
    }

    /// Adds what another look found.
    pub fn add(&mut self, other: Looked) {
        self.found.extend(other.found);
        self.refused.extend(other.refused);
        for (session, count) in other.unusable {
            *self.unusable.entry(session).or_default() += count;
        }
    }
}

/// The session records below the directory of each agent.
#[derive(Clone, Debug)]
pub struct Records {
    directories: Vec<(Agent, PathBuf)>,
}

/// Where the agents keep the session records of this machine, or why that cannot be told.
pub fn here() -> Result<Records, SettingsError> {
    let each = Agent::ALL.into_iter();
    let directories = each.map(|agent| Ok((agent, agent.records_directory()?)));
    Ok(Records {
        directories: directories.collect::<Result<_, SettingsError>>()?,
    })
}

impl Records {
    /// Those of one agent below this directory, which the agent keeps its settings in. It need not be
    /// there.
    pub fn below(agent: Agent, directory: PathBuf) -> Records {
        Records {
            directories: vec![(agent, directory)],
        }
    }

    /// The records of a session of an agent and of its subagents.
    pub fn of(&self, agent: Agent, session: &SessionId) -> Looked {
        let mut looked = Looked::default();
        for (of, directory) in &self.directories {
            if *of == agent {
                let found = agent.records_of(directory, session);
                looked.add(Looked::of_an_adapter(agent, found));
            }
        }
        looked
    }

    /// The records of every session.
    pub fn all(&self) -> Looked {
        let mut looked = Looked::default();
        for (agent, directory) in &self.directories {
            looked.add(Looked::of_an_adapter(*agent, agent.all_records(directory)));
        }
        looked
    }
}

/// Reads all of the record of `agent` at `path`, at `at`. A line that could not be read before and is
/// read now is told as that, by `before`.
pub fn read_file(
    agent: Agent,
    path: &Path,
    at: Moment,
    repos: &Repos,
    before: &UnreadBefore,
) -> Result<Read, SourceError> {
    let failed = |error| SourceError::io("reading a transcript file", path, error);
    let mut from = match File::open(path) {
        Ok(opened) => BufReader::new(opened),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Read {
                gone: true,
                ..Read::default()
            });
        }
        Err(error) => return Err(failed(error)),
    };
    let mut reading = agent.reading(path);
    let mut held = Vec::new();
    let unfinished = loop {
        match next_piece(&mut from, &mut held).map_err(failed)? {
            Piece::Line(line) => reading.line(line, at, repos, before),
            Piece::Unfinished => break true,
            Piece::End => break false,
        }
    };
    Ok(Read {
        unfinished,
        ..reading.told()
    })
}
