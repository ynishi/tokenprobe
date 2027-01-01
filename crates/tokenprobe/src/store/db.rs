//! One file of the store: a SQLite database that holds one aggregate.
//!
//! ```text
//! read    no file, no ledger of JSON lines ─> nothing is held, and nothing is made
//!         otherwise ─> open ─> form ─> take in what that ledger has more ─> one snapshot
//! read_on the same, and what is asked next is answered from that snapshot too, until a write
//! write   make ─> open ─> form ─> take in ─> one transaction, all or none
//! ```
//!
//! The form of a file is a number: its thousands say what the tables mean, and the rest how many
//! steps under `migrations/` were done. A step only adds a table, or a column that may be empty, so
//! a program that knows fewer steps goes on. It does not look at what it does not know: where a row
//! would say something wrong without a new column, the rows are in a new table instead. A step that
//! changes a meaning takes the next thousand, and an older program then refuses that file alone.

use std::cell::{Cell, OnceCell};
use std::fs::{DirBuilder, OpenOptions};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::{Connection, ErrorCode, OpenFlags, Transaction, TransactionBehavior};
use tokenprobe_core::ports::{Aggregate, RepositoryFailed};

use crate::store::failed::{Fault, Loss, StoreFailed};
use crate::store::old::{self, Follow, Old};
use crate::store::place::Place;

/// What the tables mean. A program refuses a file of another number.
const MEANING: i64 = 1;
/// How many steps can be told apart within one meaning.
const STEPS: i64 = 1000;
/// How long to wait before a lock that SQLite does not wait for itself is asked for again.
const RETRY: Duration = Duration::from_millis(20);
/// The room for pages of a file, used as far as a command needs it. A page that a long write has no
/// room for is written more than once.
const CACHE_KIB: i64 = 64 * 1024;
/// How many statements are kept ready: more than any repository has.
const READY: usize = 64;

/// What is particular to the file of one aggregate.
pub(crate) struct Kind {
    pub of: Aggregate,
    pub file: &'static str,
    /// The steps of its form, the first one first.
    pub steps: &'static [&'static str],
    pub old: Old,
    pub loss: Loss,
}

/// The file of one aggregate, opened when it is first asked for something.
pub(crate) struct File {
    kind: &'static Kind,
    path: PathBuf,
    old: PathBuf,
    wait: Duration,
    open: OnceCell<Connection>,
    reads_on: Cell<ReadsOn>,
}

/// What [`File::read_on`] goes on to answer from.
#[derive(Clone, Copy)]
enum ReadsOn {
    /// It was asked nothing yet.
    Nothing,
    /// Nothing was ever kept when it was first asked.
    NoFile,
    /// The transaction that is open.
    Snapshot,
}

impl File {
    pub fn of(kind: &'static Kind, place: &Place, wait: Duration) -> File {
        File {
            kind,
            path: place.store.join(kind.file),
            old: place.old.clone(),
            wait,
            open: OnceCell::new(),
            reads_on: Cell::new(ReadsOn::Nothing),
        }
    }

    /// Reads one snapshot; none when nothing was ever kept.
    pub fn read<T>(
        &self,
        what: impl FnOnce(&Connection) -> Result<T, Fault>,
    ) -> Result<Option<T>, RepositoryFailed> {
        if !self.is_any()? {
            return Ok(None);
        }
        let read = self.with(|db| {
            self.catch_up(db)?;
            let snapshot = Transaction::new_unchecked(db, TransactionBehavior::Deferred)?;
            let read = what(&snapshot)?;
            snapshot.finish()?;
            Ok(read)
        });
        read.map(Some)
    }

    /// Reads the snapshot of the first question, whatever another process writes since: until this
    /// one writes, or lets it go. A writer is not kept waiting by it.
    pub fn read_on<T>(
        &self,
        what: impl FnOnce(&Connection) -> Result<T, Fault>,
    ) -> Result<Option<T>, RepositoryFailed> {
        match self.reads_on.get() {
            ReadsOn::NoFile => return Ok(None),
            ReadsOn::Snapshot => {}
            ReadsOn::Nothing => {
                if !self.is_any()? {
                    self.reads_on.set(ReadsOn::NoFile);
                    return Ok(None);
                }
                self.with(|db| {
                    self.catch_up(db)?;
                    Ok(db.execute_batch("BEGIN DEFERRED")?)
                })?;
                self.reads_on.set(ReadsOn::Snapshot);
            }
        }
        self.with(what).map(Some)
    }

    /// Lets go of the snapshot that is read on: what is asked next is answered as it stands then.
    pub fn let_go(&self) -> Result<(), RepositoryFailed> {
        if let ReadsOn::Snapshot = self.reads_on.replace(ReadsOn::Nothing) {
            self.with(|db| {
                // SQLite ends a transaction by itself on some failures.
                if !db.is_autocommit() {
                    db.execute_batch("COMMIT")?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Writes in one transaction: all of it, or none when it fails.
    pub fn write<T>(
        &self,
        what: impl FnOnce(&Connection) -> Result<T, Fault>,
    ) -> Result<T, RepositoryFailed> {
        self.let_go()?;
        self.with(|db| {
            self.catch_up(db)?;
            in_one(db, what)
        })
    }

    /// Takes in one part more of the ledger of JSON lines. True when nothing of it is left; what
    /// waited for something else of it is settled then. It is for a file that is opened for this
    /// alone: see how it writes.
    pub fn follow(
        &self,
        budget: Duration,
        settle: impl FnOnce(&Connection) -> Result<(), Fault>,
    ) -> Result<bool, RepositoryFailed> {
        if !self.has_old()? {
            return Ok(true);
        }
        self.with(|db| {
            if old::is_followed(db, &self.old)? {
                return Ok(true);
            }
            // A step does not wait for the disk to have it. When it is lost, how far was read is lost
            // with it, and the ledger is still there.
            db.pragma_update(None, "synchronous", "normal")?;
            in_one(db, |db| {
                let until = Instant::now() + budget;
                let done = old::step(db, &self.old, &self.kind.old, until)?;
                if done {
                    settle(db)?;
                }
                Ok(done)
            })
        })
    }

    /// Whether anything can be held: here, or in a ledger that was not looked at yet.
    /// That it cannot be told is no reason to say that nothing is.
    fn is_any(&self) -> Result<bool, RepositoryFailed> {
        if self.open.get().is_some() {
            return Ok(true);
        }
        Ok(self.is_there()? || self.has_old()?)
    }

    /// Whether the file itself is there. It is not made by asking.
    pub fn is_there(&self) -> Result<bool, RepositoryFailed> {
        self.path.try_exists().map_err(|source| {
            self.fails(StoreFailed::Io {
                doing: "reading",
                path: self.path.clone(),
                source,
            })
        })
    }

    /// Whether there is a ledger of JSON lines.
    fn has_old(&self) -> Result<bool, RepositoryFailed> {
        old::is_there(&self.old).map_err(|fault| self.fault(fault))
    }

    fn with<T>(
        &self,
        what: impl FnOnce(&Connection) -> Result<T, Fault>,
    ) -> Result<T, RepositoryFailed> {
        what(self.connection()?).map_err(|fault| self.fault(fault))
    }

    /// An aggregate of few entries is up to date before anything is asked of it.
    fn catch_up(&self, db: &Connection) -> Result<(), Fault> {
        match self.kind.old.follow {
            Follow::InSteps => return Ok(()),
            Follow::BeforeUse => {}
        }
        if old::is_followed(db, &self.old)? {
            return Ok(());
        }
        in_one(db, |db| old::follow(db, &self.old, &self.kind.old))
    }

    fn connection(&self) -> Result<&Connection, RepositoryFailed> {
        if let Some(open) = self.open.get() {
            return Ok(open);
        }
        make(&self.path).map_err(|failed| self.fails(failed))?;
        let opened = open(&self.path, self.wait).map_err(|fault| self.fault(fault))?;
        if !self.formed(&opened).map_err(|fault| self.fault(fault))? {
            return Err(self.fails(StoreFailed::Newer(self.path.clone())));
        }
        Ok(self.open.get_or_init(|| opened))
    }

    /// Brings the file to the form this program writes. False when it is of another meaning.
    fn formed(&self, db: &Connection) -> Result<bool, Fault> {
        let form = || db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0));
        let steps_of = |form: i64| match form {
            0 => Some(0),
            form if form / STEPS == MEANING => Some(form % STEPS),
            _ => None,
        };
        let known = self.kind.steps.len();
        let missing = |done: i64| usize::try_from(done).is_ok_and(|done| done < known);
        match steps_of(form()?) {
            None => return Ok(false),
            Some(done) if !missing(done) => return Ok(true),
            Some(_) => {}
        }
        in_one(db, |db| {
            // Another process may have done them meanwhile.
            let Some(done) = steps_of(form()?) else {
                return Ok(false);
            };
            for (step, number) in self.kind.steps.iter().zip(1..) {
                if number > done {
                    db.execute_batch(step)?;
                    db.pragma_update(None, "user_version", MEANING * STEPS + number)?;
                }
            }
            Ok(true)
        })
    }

    fn fault(&self, fault: Fault) -> RepositoryFailed {
        self.fails(StoreFailed::of(self.path.clone(), self.kind.loss, fault))
    }

    fn fails(&self, failed: StoreFailed) -> RepositoryFailed {
        RepositoryFailed {
            of: self.kind.of,
            why: Box::new(failed),
        }
    }
}

/// Makes the file of a database, for its owner alone. SQLite gives the files beside it the same
/// rights.
pub(crate) fn make(path: &Path) -> Result<(), StoreFailed> {
    let failed = |path: &Path| {
        let path = path.to_path_buf();
        move |source| StoreFailed::Io {
            doing: "making",
            path,
            source,
        }
    };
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
        directory.create(above).map_err(failed(above))?;
    }
    file.open(path).map_err(failed(path))?;
    Ok(())
}

/// A transaction that takes the lock at its start, so that what it reads is what it writes over.
fn in_one<T>(
    db: &Connection,
    what: impl FnOnce(&Connection) -> Result<T, Fault>,
) -> Result<T, Fault> {
    let writing = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let written = what(&writing)?;
    writing.commit()?;
    Ok(written)
}

fn open(path: &Path, wait: Duration) -> Result<Connection, Fault> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(wait)?;
    let since = Instant::now();
    // A reader and a writer then do not wait for one another. SQLite does not wait for the lock
    // this takes when the file is new.
    loop {
        match db.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(())) {
            Err(error) if is_busy(&error) && since.elapsed() < wait => thread::sleep(RETRY),
            done => break done?,
        }
    }
    // A label is made once and by no one again.
    db.pragma_update(None, "synchronous", "full")?;
    db.pragma_update(None, "foreign_keys", true)?;
    db.pragma_update(None, "cache_size", -CACHE_KIB)?;
    db.set_prepared_statement_cache_capacity(READY);
    Ok(db)
}

fn is_busy(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}
