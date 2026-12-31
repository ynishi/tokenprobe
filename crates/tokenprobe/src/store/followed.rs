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
use tokenprobe_core::domain::words::{AgentId, Moment, SessionId};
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
}

/// The columns of a mark, in the order [`mark`] reads them and [`keep`] writes them.
const COLUMNS: &str = "session, agent, size, modified_unix_nanos, beside";

fn each(mut rows: Rows) -> Result<Vec<Mark>, Fault> {
    let mut marks = Vec::new();
    while let Some(row) = rows.next()? {
        marks.push(mark(row)?);
    }
    Ok(marks)
}

fn mark(row: &Row) -> Result<Mark, Fault> {
    let agent = row.get::<_, String>(1)?;
    Ok(Mark {
        session: word(row.get::<_, String>(0)?, SessionId::kept)?,
        agent: maybe(Some(agent).filter(|id| !id.is_empty()), AgentId::kept)?,
        size: row.get::<_, i64>(2)?.cast_unsigned(),
        modified: Moment::at(row.get(3)?),
        beside: row.get(4)?,
    })
}

/// Puts a mark in the place of the one before.
pub(crate) fn keep(db: &Connection, mark: &Mark) -> Result<(), Fault> {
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
