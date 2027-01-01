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
//! a file ─> read_file() ─> its first line says whose it is ─> all it tells
//!                                 └─ named as a record, and it does not say ─> counted, not read
//! ```
//!
//! Where the records of an agent are, how they are named, what its lines say and what a record rests
//! on beside them is asked of [`Recorded`]. Here is what rests on a file growing alone.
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

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};

use tokenprobe_core::domain::words::{AgentId, Moment, SessionId};

pub use self::follow::{Following, ReadOn, Why, is_to_read};
use self::lines::{Piece, next_piece};
use crate::adapters::shared::found::{self, Follow, RecordName, RestsOn};
use crate::adapters::shared::read::{Read, SourceError};
use crate::adapters::shared::repos::Repos;
use crate::adapters::shared::unread::UnreadBefore;
use crate::adapters::{self, Agent, Kept, Recorded};

/// Whose record it is. Ids and the name of its file alone.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Of {
    /// The agent that writes it.
    pub agent: Recorded,
    /// The session.
    pub session: SessionId,
    /// The run of a subagent; none for the session itself.
    pub run: Option<AgentId>,
    /// Whether it is known by its run or by the name of its file.
    pub by: Follow,
}

/// How a record, and what it rests on beside its lines, stood when it was looked at. It is only ever
/// asked whether two are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// Its size, in bytes.
    pub size: u64,
    /// When it was written last.
    pub modified: Moment,
    /// What it rests on beside its lines, as a number: its adapter says what it stands for. None of
    /// one that rests on its lines alone.
    pub beside: Option<i64>,
}

/// A record that is there. It holds a path, so it is not written anywhere.
pub struct Found {
    /// Whose it is.
    pub of: Of,
    /// How it stood.
    pub stamp: Stamp,
    /// How it is followed, as its adapter says.
    pub follow: Follow<RestsOn>,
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
    /// The files named as records whose first line does not say whose they are. They are not read.
    pub without_owner: BTreeSet<RecordName>,
}

impl Looked {
    /// What an adapter found of the records of `agent`.
    fn of_an_adapter(agent: Recorded, looked: found::Looked) -> Looked {
        let found = looked.found.into_iter().map(|record| {
            let (by, beside) = match &record.follow {
                Follow::Run(rests) => (Follow::Run(()), Some(rests.number)),
                Follow::File(name) => (Follow::File(name.clone()), None),
            };
            Found {
                of: Of {
                    agent,
                    session: record.session,
                    run: record.agent,
                    by,
                },
                stamp: Stamp {
                    size: record.size,
                    modified: record.modified,
                    beside,
                },
                follow: record.follow,
                path: record.path,
            }
        });
        Looked {
            found: found.collect(),
            refused: looked.refused,
            unusable: looked.unusable,
            without_owner: looked.without_owner,
        }
    }

    /// Adds what another look found.
    pub fn add(&mut self, other: Looked) {
        self.found.extend(other.found);
        self.refused.extend(other.refused);
        for (session, count) in other.unusable {
            *self.unusable.entry(session).or_default() += count;
        }
        self.without_owner.extend(other.without_owner);
    }
}

/// The session records below the directory of each agent.
#[derive(Clone, Debug)]
pub struct Records {
    kept: Vec<Kept>,
    /// Why the directory of an agent cannot be told.
    refused: Vec<String>,
}

/// Where the agents keep the session records of this machine, or why that cannot be told of any.
pub fn here() -> Result<Records, String> {
    let mut kept = Vec::new();
    let mut refused = Vec::new();
    for agent in Agent::ALL.into_iter().filter_map(Agent::recorded) {
        match agent.records_directory() {
            Ok(directory) => kept.push(agent.kept_below(directory)),
            Err(why) => refused.push(why),
        }
    }
    match refused.first() {
        Some(why) if kept.is_empty() => Err(why.clone()),
        _ => Ok(Records { kept, refused }),
    }
}

impl Records {
    /// Those of one agent below this directory, which the agent keeps its records in. It need not be
    /// there.
    pub fn below(agent: Recorded, directory: PathBuf) -> Records {
        Records {
            kept: vec![agent.kept_below(directory)],
            refused: Vec::new(),
        }
    }

    /// Whether an agent that is heard by its records alone has its directory here.
    pub fn has_one_heard_by_records_alone(&self) -> bool {
        self.kept.iter().any(Kept::is_heard_by_records_alone)
    }

    /// The records of a session of an agent and of its subagents.
    pub fn of(&mut self, agent: Recorded, session: &SessionId) -> Looked {
        let mut looked = Looked::default();
        for kept in self.kept.iter_mut().filter(|kept| kept.agent() == agent) {
            looked.add(Looked::of_an_adapter(agent, kept.of(session)));
        }
        looked
    }

    /// The records of every session.
    pub fn all(&mut self) -> Looked {
        let mut looked = Looked {
            refused: self.refused.clone(),
            ..Looked::default()
        };
        for kept in &mut self.kept {
            looked.add(Looked::of_an_adapter(kept.agent(), kept.all()));
        }
        looked
    }
}

/// Reads all of the record at `path`, of whichever agent its first line says, at `at`. A line that
/// could not be read before and is read now is told as that, by `before`.
pub fn read_file(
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
    let mut reading = None;
    let mut held = Vec::new();
    let unfinished = loop {
        match next_piece(&mut from, &mut held).map_err(failed)? {
            Piece::Line(line) => {
                if reading.is_none() && Recorded::is_without_owner(path, line) {
                    return Ok(Read {
                        beside: adapters::without_owner(1),
                        ..Read::default()
                    });
                }
                reading
                    .get_or_insert_with(|| Recorded::of_first_line(line).reading(path))
                    .line(line, at, repos, before);
            }
            Piece::Unfinished => break true,
            Piece::End => break false,
        }
    };
    // One of no whole line says nothing of whose it is: what lies beside one of Claude Code is told.
    let reading = reading.unwrap_or_else(|| Recorded::ClaudeCode.reading(path));
    Ok(Read {
        unfinished,
        ..reading.told()
    })
}
