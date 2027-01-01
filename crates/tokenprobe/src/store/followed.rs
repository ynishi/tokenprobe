//! How far the session records were read, in the file of the calls: `call.db` (ADR-182).
//!
//! ```text
//! what a record tells + its mark ─> CallStore::take ─> one transaction ─> the facts, the mark
//! ```
//!
//! Where a mark is held, all that the record told as it stood so is in the same file. So a file that is
//! put in the place of another brings its own marks, and one that is gone takes them with it. A mark
//! is no fact of a call: it takes the place of the one before, and an import makes none.

use rusqlite::{Connection, OptionalExtension, Row, Rows};
use tokenprobe_core::domain::words::{AgentId, ClientName, Moment, SessionId};
use tokenprobe_core::ports::RepositoryFailed;

use crate::store::db::File;
use crate::store::failed::Fault;
use crate::store::value::{maybe, word};

/// How a session record stood when all it told was taken in. The last three are only compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The session it is of.
    pub session: SessionId,
    /// The subagent it is of; none for the session itself.
    pub agent: Option<AgentId>,
    /// Its size.
    pub size: u64,
    /// When it was written last.
    pub modified: Moment,
    /// What it rests on beside its lines, as a number: who gives the mark says what it stands for.
    pub beside: i64,
}

/// How a session record that is known by the name of its file stood when all it told was taken in.
/// The last two are only compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMark {
    /// The client that writes it.
    pub client: ClientName,
    /// The name of its file, without the directory: who gives the mark says what it is made of.
    pub name: String,
    /// The session it is of.
    pub session: SessionId,
    /// The subagent it is of; none for the session itself.
    pub agent: Option<AgentId>,
    /// Its size.
    pub size: u64,
    /// When it was written last.
    pub modified: Moment,
}

/// A mark that is kept with what the record told.
pub(crate) enum Marking {
    /// Of a record that is known by the run it is of.
    Run(Mark),
    /// Of one that is known by the name of its file.
    File(FileMark),
}

/// How far the records were read. It is asked of the file that is in the store now.
pub struct Followed(pub(crate) File);

impl Followed {
    /// Since when records are followed. Where the file is there and does not say it, `now` from then
    /// on. None where there is no file, and none is made.
    pub fn since(&self, now: Moment) -> Result<Option<Moment>, RepositoryFailed> {
        if self.0.is_there()? {
            self.begin(now).map(Some)
        } else {
            Ok(None)
        }
    }

    /// The same, and the file is made. Where it is said already nothing is written, so no other
    /// process that writes is waited for.
    pub fn begin(&self, now: Moment) -> Result<Moment, RepositoryFailed> {
        let held = self.0.read(|db| {
            let mut read = db.prepare_cached("SELECT at_unix_nanos FROM followed_since")?;
            Ok(read.query_row([], |row| row.get(0)).optional()?)
        })?;
        if let Some(at) = held.flatten() {
            return Ok(Moment::at(at));
        }
        self.0.write(|db| {
            // Another process may have said it meanwhile: that one stays, and is given.
            let at = db.query_row(
                "INSERT INTO followed_since (one, at_unix_nanos) VALUES (1, ?1)
                 ON CONFLICT (one) DO UPDATE SET at_unix_nanos = at_unix_nanos
                 RETURNING at_unix_nanos",
                [now.nanos()],
                |row| row.get(0),
            )?;
            Ok(Moment::at(at))
        })
    }

    /// The marks of the records of a session.
    pub fn of(&self, session: &SessionId) -> Result<Vec<Mark>, RepositoryFailed> {
        let marks = self.0.read(|db| {
            let mut read = db.prepare_cached(&format!(
                "SELECT {COLUMNS} FROM followed WHERE session = ?1"
            ))?;
            let rows = read.query([session.as_str()])?;
            each(rows)
        })?;
        Ok(marks.unwrap_or_default())
    }

    /// Every mark.
    pub fn all(&self) -> Result<Vec<Mark>, RepositoryFailed> {
        let marks = self.0.read(|db| {
            let mut read = db.prepare_cached(&format!("SELECT {COLUMNS} FROM followed"))?;
            let rows = read.query([])?;
            each(rows)
        })?;
        Ok(marks.unwrap_or_default())
    }

    /// The marks of every record of a client that is known by the name of its file, in the order of
    /// the names.
    pub fn files(&self, client: &ClientName) -> Result<Vec<FileMark>, RepositoryFailed> {
        let marks = self.0.read(|db| {
            let mut read = db.prepare_cached(&format!(
                "SELECT {FILE_COLUMNS} FROM followed_file WHERE client = ?1 ORDER BY name"
            ))?;
            let mut rows = read.query([client.as_str()])?;
            let mut marks = Vec::new();
            while let Some(row) = rows.next()? {
                marks.push(file_mark(row)?);
            }
            Ok(marks)
        })?;
        Ok(marks.unwrap_or_default())
    }
}

/// The columns of a mark, in the order [`mark`] reads them and [`keep`] writes them.
const COLUMNS: &str = "session, agent, size, modified_unix_nanos, beside";
/// The same of a mark by the name of a file.
const FILE_COLUMNS: &str = "client, name, session, agent, size, modified_unix_nanos";

fn each(mut rows: Rows) -> Result<Vec<Mark>, Fault> {
    let mut marks = Vec::new();
    while let Some(row) = rows.next()? {
        marks.push(mark(row)?);
    }
    Ok(marks)
}

/// The run a mark is of, as its column says it: an empty one is the session itself.
fn agent_of(column: String) -> Result<Option<AgentId>, Fault> {
    maybe(Some(column).filter(|id| !id.is_empty()), AgentId::kept)
}

fn file_mark(row: &Row) -> Result<FileMark, Fault> {
    Ok(FileMark {
        client: word(row.get::<_, String>(0)?, ClientName::kept)?,
        name: row.get(1)?,
        session: word(row.get::<_, String>(2)?, SessionId::kept)?,
        agent: agent_of(row.get(3)?)?,
        size: row.get::<_, i64>(4)?.cast_unsigned(),
        modified: Moment::at(row.get(5)?),
    })
}

fn mark(row: &Row) -> Result<Mark, Fault> {
    Ok(Mark {
        session: word(row.get::<_, String>(0)?, SessionId::kept)?,
        agent: agent_of(row.get(1)?)?,
        size: row.get::<_, i64>(2)?.cast_unsigned(),
        modified: Moment::at(row.get(3)?),
        beside: row.get(4)?,
    })
}

/// Puts a mark in the place of the one before.
pub(crate) fn keep(db: &Connection, marking: &Marking) -> Result<(), Fault> {
    match marking {
        Marking::Run(mark) => keep_of_run(db, mark),
        Marking::File(mark) => keep_of_file(db, mark),
    }
}

fn keep_of_file(db: &Connection, mark: &FileMark) -> Result<(), Fault> {
    let mut put = db.prepare_cached(&format!(
        "INSERT OR REPLACE INTO followed_file ({FILE_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
    ))?;
    put.execute((
        mark.client.as_str(),
        mark.name.as_str(),
        mark.session.as_str(),
        mark.agent.as_ref().map_or("", AgentId::as_str),
        mark.size.cast_signed(),
        mark.modified.nanos(),
    ))?;
    Ok(())
}

fn keep_of_run(db: &Connection, mark: &Mark) -> Result<(), Fault> {
    let mut put = db.prepare_cached(&format!(
        "INSERT OR REPLACE INTO followed ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5)"
    ))?;
    put.execute((
        mark.session.as_str(),
        mark.agent.as_ref().map_or("", AgentId::as_str),
        mark.size.cast_signed(),
        mark.modified.nanos(),
        mark.beside,
    ))?;
    Ok(())
}
