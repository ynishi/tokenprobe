//! The ledger of JSON lines that tokenprobe kept up to 0.3.0, read into the files of the store.
//!
//! ```text
//! ledger.jsonl   {"v":1,"entries":[{"label":{..}},{"chart":{..}}]}
//!                       │ each file looks for the entries of its own aggregate
//!                       v
//!                 the entries + how far was read ─> one transaction
//!                       │
//!                       └─ the next time: what follows that place. An older program that still
//!                          runs goes on to write there, and what it writes comes in too
//! ```
//!
//! The ledger is never changed and never removed. When the bytes before the place that was read to
//! are not the ones that were there, it is another ledger, and is read from its start: a fact is
//! held once however often it is told, and of the other entries those that were taken in before are
//! left out, so that nothing written here since is put back.
//!
//! A line that ends without a line break is a write that is going on, or one that was cut off: it is
//! left for the next time. An entry that cannot be read is passed over, and said with its line.

mod call;
mod chart;
mod dto;
mod label;
mod plain;
mod subagent;
mod window;

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Instant;

use memchr::memmem;
use rusqlite::{Connection, ErrorCode, OptionalExtension};
use serde::Deserialize;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

pub(crate) use call::{CALL, settle as settle_calls};
pub(crate) use chart::CHART;
pub(crate) use label::LABEL;
pub(crate) use plain::{GROUP, PRICE, RULES};
pub(crate) use subagent::{SUBAGENT, settle as settle_subagents};

use crate::store::failed::Fault;
use window::{Next, Window};

/// How many bytes tell a ledger from another. The end of a line holds ids and times of its own.
const BEFORE: u64 = 512;
/// How many entries are read before the clock is.
const ENTRIES: u64 = 64;
/// The room for reading: the lines are long.
const ROOM: usize = 1 << 16;

/// Every kind of entry there is.
const KINDS: [&str; 12] = [
    "call",
    "unread",
    "link",
    "made",
    "made_in",
    "made_in_skill",
    "worked_on",
    "chart",
    "rules",
    "prices",
    "group",
    "label",
];

/// When a file takes in what the ledger has more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Follow {
    /// Before anything is asked of it: its entries are few.
    BeforeUse,
    /// A part at a time, when it is told to.
    InSteps,
}

/// What a file takes from the ledger.
pub(crate) struct Old {
    pub follow: Follow,
    /// The kinds of its entries.
    pub kinds: &'static [&'static str],
    /// Takes one entry in: its kind, and what it holds.
    pub take: fn(&Connection, &str, &RawValue) -> Result<(), PassedBy>,
}

/// Why an entry is not taken in.
pub(crate) enum PassedBy {
    /// It cannot be read, or a part of it, or it rests on something that was lost. The next one is
    /// tried.
    Entry(String),
    /// The file of the store failed: nothing goes on.
    Store(Fault),
}

/// What goes wrong in an entry is of the entry, but for a failure of SQLite that is no refusal of
/// the row, such as one for an id that is held.
impl From<Fault> for PassedBy {
    fn from(fault: Fault) -> PassedBy {
        match fault {
            Fault::Sqlite(error)
                if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) =>
            {
                PassedBy::Entry(error.to_string())
            }
            Fault::Sqlite(_) | Fault::Old { .. } => PassedBy::Store(fault),
            Fault::Json(_)
            | Fault::Value { .. }
            | Fault::Chart { .. }
            | Fault::Prices(_)
            | Fault::Shipped => PassedBy::Entry(fault.to_string()),
        }
    }
}

impl From<rusqlite::Error> for PassedBy {
    fn from(error: rusqlite::Error) -> PassedBy {
        Fault::from(error).into()
    }
}

impl From<serde_json::Error> for PassedBy {
    fn from(error: serde_json::Error) -> PassedBy {
        PassedBy::Entry(error.to_string())
    }
}

/// How far the ledger was read.
#[derive(Default)]
struct Place {
    bytes: u64,
    /// Where the line ends, when the place is in the middle of one.
    ends: Option<u64>,
    /// The lines that were come by, that one with them.
    lines: i64,
    /// The digest of the bytes just before.
    before: Vec<u8>,
    unknown: i64,
}

/// Something of the ledger that was passed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damaged {
    /// The line.
    pub line: u64,
    /// Why.
    pub why: String,
}

/// What one file passed over of the ledger.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PassedOver {
    /// The entries that could not be read, by line.
    pub damaged: Vec<Damaged>,
    /// How many entries are of a kind this tokenprobe does not know. Only the file of the calls
    /// reads every line, so it alone counts them.
    pub unknown: u64,
}

/// What this file passed over so far.
pub(crate) fn passed_over(db: &Connection) -> Result<PassedOver, Fault> {
    let mut read = db.prepare("SELECT line, why FROM old_damaged ORDER BY line, why")?;
    let damaged = read.query_map([], |row| {
        Ok(Damaged {
            line: row.get::<_, i64>(0)?.cast_unsigned(),
            why: row.get(1)?,
        })
    })?;
    let damaged = damaged.collect::<Result<_, _>>()?;
    let unknown = place(db)?.map_or(0, |place| place.unknown.cast_unsigned());
    Ok(PassedOver { damaged, unknown })
}

/// Whether there is a ledger. There is none when nothing is at the path, and for no other reason:
/// what cannot be looked at, or is no file, is an error.
pub(crate) fn is_there(path: &Path) -> Result<bool, Fault> {
    match fs::metadata(path) {
        Ok(of) if of.is_file() => Ok(true),
        Ok(_) => Err(at(path, io::Error::other("it is no file"))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(at(path, error)),
    }
}

/// The ledger, when there is one.
fn ledger(path: &Path) -> Result<Option<File>, Fault> {
    // Looked at before it is opened: to open what is no file can wait for another program.
    if !is_there(path)? {
        return Ok(None);
    }
    match File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(at(path, error)),
    }
}

/// Whether all there is of the ledger was taken in. It asks this of every use of a file, so it
/// takes no lock and reads no more than the end of what was read.
pub(crate) fn is_followed(db: &Connection, path: &Path) -> Result<bool, Fault> {
    let failed = |source| at(path, source);
    let Some(mut file) = ledger(path)? else {
        return Ok(true);
    };
    let Some(place) = place(db)? else {
        return Ok(false);
    };
    let length = file.metadata().map_err(failed)?.len();
    if length < place.bytes || before(&mut file, place.bytes).map_err(failed)? != place.before {
        return Ok(false);
    }
    if length == place.bytes {
        return Ok(true);
    }
    if place.ends.is_some() {
        return Ok(false);
    }
    // What follows may be a write that was cut off, which stays.
    let end = Window::at(file, place.bytes).end_of_line();
    Ok(end.map_err(failed)?.is_none())
}

/// Takes in all that follows the place that was read to, and moves it: in the transaction of `db`.
/// It is for the few entries of one kind, so a line that does not name the kind is not taken apart.
pub(crate) fn follow(db: &Connection, path: &Path, old: &Old) -> Result<(), Fault> {
    let failed = |source| at(path, source);
    let Some(mut file) = ledger(path)? else {
        return Ok(());
    };
    let (mut place, from_start) = start(db, path, &mut file)?;
    let mut taking = Taking {
        db,
        old,
        times: Some(HashMap::new()),
        from_start,
        unknown: place.unknown,
    };
    file.seek(SeekFrom::Start(place.bytes)).map_err(failed)?;
    let mut reader = BufReader::with_capacity(ROOM, file);
    let marks: Vec<_> = old
        .kinds
        .iter()
        .map(|kind| format!("{{\"{kind}\""))
        .collect();
    let marks: Vec<_> = marks.iter().map(memmem::Finder::new).collect();
    let mut line = Vec::new();
    loop {
        line.clear();
        reader.read_until(b'\n', &mut line).map_err(failed)?;
        if line.last() != Some(&b'\n') {
            break;
        }
        place.lines += 1;
        place.bytes += line.len() as u64;
        if marks.iter().any(|mark| mark.find(&line).is_some()) {
            taking.line(place.lines, &line)?;
        }
    }
    place.unknown = taking.unknown;
    keep(db, path, reader.get_mut(), place)
}

/// Takes in a part of what follows, until a time: every entry is a fact, held once however often it
/// is told. A line can be most of the ledger, so the place can be in the middle of one. True when
/// nothing is left.
pub(crate) fn step(db: &Connection, path: &Path, old: &Old, until: Instant) -> Result<bool, Fault> {
    let failed = |source| at(path, source);
    let Some(mut file) = ledger(path)? else {
        return Ok(true);
    };
    let (mut place, from_start) = start(db, path, &mut file)?;
    let mut taking = Taking {
        db,
        old,
        times: None,
        from_start,
        unknown: place.unknown,
    };
    let mut window = Window::at(file, place.bytes);
    let mut read = 0;
    let done = loop {
        read += 1;
        if read % ENTRIES == 0 && Instant::now() >= until {
            break false;
        }
        let Some(end) = place.ends else {
            let Some(end) = window.end_of_line().map_err(failed)? else {
                break true;
            };
            place.lines += 1;
            if window.open(end).map_err(failed)? {
                place.ends = Some(end);
            } else {
                taking.passes(place.lines, "a line that holds no entries")?;
                window.go(end);
            }
            continue;
        };
        match window.entry(end).map_err(failed)? {
            Next::Entry(entry) => taking.entry(place.lines, window.bytes(entry))?,
            Next::End => {
                window.go(end);
                place.ends = None;
            }
            Next::Broken => {
                taking.passes(place.lines, "the rest of the line is no entry")?;
                window.go(end);
                place.ends = None;
            }
        }
    };
    place.bytes = window.place();
    place.unknown = taking.unknown;
    keep(db, path, &mut window.into_file(), place)?;
    Ok(done)
}

/// Where to go on from, and whether that is the start of the ledger.
fn start(db: &Connection, path: &Path, file: &mut File) -> Result<(Place, bool), Fault> {
    if let Some(place) = place(db)? {
        let same = before(file, place.bytes).map_err(|source| at(path, source))?;
        if same == place.before {
            return Ok((place, false));
        }
    }
    db.execute("DELETE FROM old_damaged", [])?;
    Ok((Place::default(), true))
}

fn keep(db: &Connection, path: &Path, file: &mut File, place: Place) -> Result<(), Fault> {
    let before = before(file, place.bytes).map_err(|source| at(path, source))?;
    let ends = place.ends.map(u64::cast_signed);
    db.execute(
        "INSERT OR REPLACE INTO old_ledger (one, bytes, ends, lines, before, unknown)
         VALUES (1, ?1, ?2, ?3, ?4, ?5)",
        (
            place.bytes.cast_signed(),
            ends,
            place.lines,
            before,
            place.unknown,
        ),
    )?;
    Ok(())
}

fn at(path: &Path, source: io::Error) -> Fault {
    Fault::Old {
        path: path.to_path_buf(),
        source,
    }
}

fn place(db: &Connection) -> Result<Option<Place>, Fault> {
    let place = db.query_row(
        "SELECT bytes, ends, lines, before, unknown FROM old_ledger",
        [],
        |row| {
            Ok(Place {
                bytes: row.get::<_, i64>(0)?.cast_unsigned(),
                ends: row.get::<_, Option<i64>>(1)?.map(i64::cast_unsigned),
                lines: row.get(2)?,
                before: row.get(3)?,
                unknown: row.get(4)?,
            })
        },
    );
    Ok(place.optional()?)
}

/// The digest of the bytes just before a place. One past the end of the file has fewer.
fn before(file: &mut File, bytes: u64) -> io::Result<Vec<u8>> {
    let from = bytes.saturating_sub(BEFORE);
    file.seek(SeekFrom::Start(from))?;
    let mut end = Vec::new();
    file.take(bytes - from).read_to_end(&mut end)?;
    Ok(Sha256::digest(&end).to_vec())
}

/// A line: its entries, each as it stands. Its version decides nothing.
#[derive(Deserialize)]
struct Line<'a> {
    #[serde(borrow)]
    entries: Vec<&'a RawValue>,
}

struct Taking<'a> {
    db: &'a Connection,
    old: &'a Old,
    /// How often each entry was come by since the start of the ledger; none where an entry can be
    /// taken in again.
    times: Option<HashMap<Vec<u8>, i64>>,
    from_start: bool,
    unknown: i64,
}

impl Taking<'_> {
    fn line(&mut self, number: i64, line: &[u8]) -> Result<(), Fault> {
        let entries = match serde_json::from_slice::<Line>(line) {
            Ok(line) => line.entries,
            Err(why) => return self.passes(number, &why.to_string()),
        };
        let mut each = entries.into_iter();
        each.try_for_each(|entry| self.entry(number, entry.get().as_bytes()))
    }

    /// An entry is one name with what it holds.
    fn entry(&mut self, line: i64, entry: &[u8]) -> Result<(), Fault> {
        let named: BTreeMap<String, &RawValue> = match serde_json::from_slice(entry) {
            Ok(named) => named,
            Err(why) => return self.passes(line, &why.to_string()),
        };
        let mut named = named.into_iter();
        let (Some((kind, holds)), None) = (named.next(), named.next()) else {
            return self.passes(line, "an entry that is not of one kind");
        };
        if !self.old.kinds.contains(&kind.as_str()) {
            self.unknown += i64::from(!KINDS.contains(&kind.as_str()));
            return Ok(());
        }
        if self.was_taken(&kind, holds)? {
            return Ok(());
        }
        match (self.old.take)(self.db, &kind, holds) {
            Ok(()) => Ok(()),
            Err(PassedBy::Entry(why)) => self.passes(line, &why),
            Err(PassedBy::Store(fault)) => Err(fault),
        }
    }

    /// Whether this entry was taken in before, when the ledger is read again from its start. The
    /// same entry can stand there more than once, so they are counted.
    fn was_taken(&mut self, kind: &str, holds: &RawValue) -> Result<bool, Fault> {
        let Some(times) = &mut self.times else {
            return Ok(false);
        };
        let said = Sha256::new_with_prefix(kind).chain_update([0]);
        let said = said.chain_update(holds.get()).finalize().to_vec();
        let mut held = self
            .db
            .prepare_cached("SELECT times FROM old_entry WHERE said = ?1")?;
        let held: i64 = held
            .query_row([&said], |row| row.get(0))
            .optional()?
            .unwrap_or(0);
        let now = if self.from_start {
            let come_by = times.entry(said.clone()).or_default();
            *come_by += 1;
            *come_by
        } else {
            held + 1
        };
        if now <= held {
            return Ok(true);
        }
        let mut keep = self
            .db
            .prepare_cached("INSERT OR REPLACE INTO old_entry (said, times) VALUES (?1, ?2)")?;
        keep.execute((said, now))?;
        Ok(false)
    }

    fn passes(&self, line: i64, why: &str) -> Result<(), Fault> {
        self.db.execute(
            "INSERT OR IGNORE INTO old_damaged (line, why) VALUES (?1, ?2)",
            (line, why),
        )?;
        Ok(())
    }
}
