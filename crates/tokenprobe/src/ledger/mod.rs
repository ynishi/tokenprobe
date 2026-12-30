//! The ledger: one file of JSON lines that is only ever added to.
//!
//! ```text
//! {"v":…,"entries":[..]}\n     one write: kept whole when its line break is there
//! {"v":…,"ent                   a write that was cut off: passed over, and gone at the next write
//! {"v":…,"#ntries":[..]}\n     a damaged line: passed over, said, and left where it is
//! {"v":<another>,..}\n         of a form not known: nothing is read
//! ```
//!
//! Lines are written in the seventh version of the form. The second holds what tool calls made, the
//! third where calls were made as well, the fourth the prices of a line of cost, the fifth what
//! tool calls worked on, the sixth the repositories of both, and the seventh the skills calls were
//! made in. Those of the earlier ones are read too, and stay as they are. A program that knows the
//! earlier ones only stops at a line of a later one: to it such a line would else be damaged, and
//! the calls on it lost.
//!
//! One process writes at a time, under a lock of the file; a write that does not get it within
//! [`LOCK_WAIT`] fails. On unix the file and the directories made for it are the owner's alone;
//! what was there keeps its permissions.

mod chart_dto;
mod dto;
mod link_dto;
mod made_dto;
mod price_dto;
mod site_dto;
mod skill_dto;

use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tokenprobe_core::app::{LedgerFailed, LedgerRead, LedgerWrite, Lines, Position, Written};
use tokenprobe_core::domain::book::Entry;

pub use chart_dto::{file_of, of_file};
use dto::{BatchDto, FormDto, NotAnEntry};

/// The version of the form of the lines written.
const VERSION: u32 = 7;
/// The oldest version of the form that is read.
const FIRST_VERSION: u32 = 1;

/// The longest a write waits for another process to let go of the ledger.
pub const LOCK_WAIT: Duration = Duration::from_secs(5);
/// How long a write waits before it asks for the lock again.
const LOCK_RETRY: Duration = Duration::from_millis(20);

/// Why the ledger cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// The file is not there.
    #[error("there is no ledger at {0}; `import` makes one")]
    Missing(PathBuf),
    /// The operating system refused.
    #[error("{doing} the ledger {path} failed: {source}")]
    Io {
        /// What was done.
        doing: &'static str,
        /// The file.
        path: PathBuf,
        /// Why it was refused.
        source: io::Error,
    },
    /// Another process kept the lock for longer than a write waits.
    #[error("the ledger {0} is locked by another process; run it again")]
    Locked(PathBuf),
    /// Another version of this program wrote a line.
    #[error(
        "line {line} of the ledger {path} is of version {version} of the form, which this \
         tokenprobe does not know"
    )]
    Form {
        /// The line, the first being one.
        line: usize,
        /// The file.
        path: PathBuf,
        /// The version it is of.
        version: u32,
    },
}

/// The ledger at a path.
#[derive(Clone)]
pub struct LedgerFile {
    path: PathBuf,
    seen: Arc<Mutex<Seen>>,
}

/// What is known of the file since it was last read or written.
#[derive(Default)]
struct Seen {
    /// How many bytes, all of them whole lines.
    bytes: u64,
    /// How many lines these are.
    lines: usize,
    /// The last of these bytes. A file that has others there is not the one that was read.
    end: Vec<u8>,
    /// The last damaged line that was said, so that a ledger read again says only what is new.
    said: usize,
}

/// How many bytes tell a file from another. The end of a line holds ids and times of its own.
const END: usize = 512;

impl Seen {
    /// Goes on over whole lines that follow.
    fn over(&mut self, bytes: &[u8]) {
        self.bytes += bytes.len() as u64;
        self.lines += bytes.iter().filter(|byte| **byte == b'\n').count();
        self.end.extend(&bytes[bytes.len().saturating_sub(END)..]);
        let more = self.end.len().saturating_sub(END);
        self.end.drain(..more);
    }

    /// What the file has after the bytes seen; none when these are not there any more.
    fn rest(&self, file: &mut File) -> io::Result<Option<Vec<u8>>> {
        let from = self.bytes - self.end.len() as u64;
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        if !bytes.starts_with(&self.end) {
            return Ok(None);
        }
        Ok(Some(bytes.split_off(self.end.len())))
    }
}

impl LedgerFile {
    fn at(path: &Path) -> LedgerFile {
        LedgerFile {
            path: path.to_path_buf(),
            seen: Arc::default(),
        }
    }

    /// The ledger at this path, which must be there.
    pub fn existing(path: &Path) -> Result<LedgerFile, FileError> {
        if path.is_file() {
            Ok(LedgerFile::at(path))
        } else {
            Err(FileError::Missing(path.to_path_buf()))
        }
    }

    /// The ledger at this path, empty when it is not there.
    pub fn made(path: &Path) -> Result<LedgerFile, FileError> {
        let ledger = LedgerFile::at(path);
        let mut directory = DirBuilder::new();
        directory.recursive(true);
        let mut file = OpenOptions::new();
        file.append(true).create(true);
        // Both take effect on what is made here alone.
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
            directory.mode(0o700);
            file.mode(0o600);
        }
        if let Some(above) = path.parent() {
            let made = directory.create(above);
            made.map_err(ledger.io("making the directory of"))?;
        }
        file.open(path).map_err(ledger.io("making"))?;
        Ok(ledger)
    }

    /// Locks the file for one write, and gives up after [`LOCK_WAIT`].
    fn lock(&self, file: &File) -> Result<(), FileError> {
        let since = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(()),
                Err(TryLockError::WouldBlock) if since.elapsed() < LOCK_WAIT => {
                    thread::sleep(LOCK_RETRY);
                }
                Err(TryLockError::WouldBlock) => return Err(FileError::Locked(self.path.clone())),
                Err(TryLockError::Error(error)) => return Err(self.io("locking")(error)),
            }
        }
    }

    fn io(&self, doing: &'static str) -> impl FnOnce(io::Error) -> FileError {
        let path = self.path.clone();
        move |source| FileError::Io {
            doing,
            path,
            source,
        }
    }

    fn read(&self, after: Position) -> Result<Lines, FileError> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let mut file = File::open(&self.path).map_err(self.io("reading"))?;
        let added = if after.0 > 0 && after.0 == seen.bytes {
            seen.rest(&mut file).map_err(self.io("reading"))?
        } else {
            None
        };
        let all = added.is_none();
        let bytes = match added {
            Some(bytes) => bytes,
            None => {
                *seen = Seen {
                    said: seen.said,
                    ..Seen::default()
                };
                let start = seen.rest(&mut file).map_err(self.io("reading"))?;
                start.unwrap_or_default()
            }
        };
        let whole = whole_lines(&bytes);
        let mut entries = Vec::new();
        let mut damaged = Vec::new();
        let lines = bytes[..whole].split_inclusive(|byte| *byte == b'\n');
        for (line, number) in lines.zip(seen.lines + 1..) {
            match parse(line) {
                Ok(batch) => entries.extend(batch),
                Err(NotAnEntry::Version(version)) => {
                    return Err(FileError::Form {
                        line: number,
                        path: self.path.clone(),
                        version,
                    });
                }
                Err(why) => damaged.push((number, why)),
            }
        }
        seen.over(&bytes[..whole]);
        self.say(&mut seen, &damaged);
        Ok(Lines {
            all,
            entries,
            unreadable: damaged.len(),
            position: Position(seen.bytes),
        })
    }

    /// Names the damaged lines that were not named yet.
    fn say(&self, seen: &mut Seen, damaged: &[(usize, NotAnEntry)]) {
        for (line, why) in damaged.iter().filter(|(line, _)| *line > seen.said) {
            // That no one reads it is no reason to stop.
            let _ = writeln!(
                io::stderr(),
                "tokenprobe: line {line} of the ledger {} cannot be read and is passed over: {why}",
                self.path.display()
            );
        }
        if let Some((last, _)) = damaged.last() {
            seen.said = seen.said.max(*last);
        }
    }

    fn write(&self, after: Position, entries: Vec<Entry>) -> Result<Written, FileError> {
        if entries.is_empty() {
            return Ok(Written::Kept(after));
        }
        let batch = BatchDto {
            v: VERSION,
            entries: entries.into_iter().map(Into::into).collect(),
        };
        let mut line =
            serde_json::to_vec(&batch).map_err(|error| self.io("writing")(error.into()))?;
        line.push(b'\n');
        let opened = OpenOptions::new().read(true).write(true).open(&self.path);
        let mut file = opened.map_err(self.io("opening"))?;
        // Held until the file is closed at the end of this function.
        self.lock(&file)?;
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let rest = seen.rest(&mut file).map_err(self.io("reading"))?;
        // A piece with no line break is a write that was cut off, which this one takes the place of.
        if after.0 != seen.bytes || rest.is_none_or(|rest| whole_lines(&rest) > 0) {
            return Ok(Written::Moved);
        }
        file.set_len(after.0)
            .and_then(|()| file.seek(SeekFrom::Start(after.0)))
            .and_then(|_| file.write_all(&line))
            .and_then(|()| file.sync_all())
            .map_err(self.io("writing"))?;
        seen.over(&line);
        Ok(Written::Kept(Position(seen.bytes)))
    }
}

/// How many bytes the whole lines take.
fn whole_lines(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |at| at + 1)
}

fn parse(line: &[u8]) -> Result<Vec<Entry>, NotAnEntry> {
    // Asked first: a line of another form need not have the shape of this one.
    let form: FormDto = serde_json::from_slice(line)?;
    if !(FIRST_VERSION..=VERSION).contains(&form.v) {
        return Err(NotAnEntry::Version(form.v));
    }
    let batch: BatchDto = serde_json::from_slice(line)?;
    batch.entries.into_iter().map(Entry::try_from).collect()
}

impl LedgerRead for LedgerFile {
    fn lines(&self, after: Position) -> Result<Lines, LedgerFailed> {
        self.read(after)
            .map_err(|error| LedgerFailed(Box::new(error)))
    }
}

impl LedgerWrite for LedgerFile {
    fn append(&mut self, after: Position, entries: Vec<Entry>) -> Result<Written, LedgerFailed> {
        self.write(after, entries)
            .map_err(|error| LedgerFailed(Box::new(error)))
    }
}
