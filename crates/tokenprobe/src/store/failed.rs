//! Why a file of the store cannot be used, and what to do about it.

use std::error::Error;
use std::io;
use std::path::PathBuf;

use rusqlite::ErrorCode;
use tokenprobe_core::domain::chart::ChartRefused;
use tokenprobe_core::domain::price::BrokenTable;

/// Why a file of the store cannot be used. It is of one aggregate: the others go on.
#[derive(Debug, thiserror::Error)]
pub enum StoreFailed {
    /// The operating system refused.
    #[error("{doing} {path} failed: {source}")]
    Io {
        /// What was done.
        doing: &'static str,
        /// The file or the directory.
        path: PathBuf,
        /// Why it was refused.
        source: io::Error,
    },
    /// Another process kept the lock for longer than this one waits.
    #[error("{0} is locked by another process; run it again")]
    Locked(PathBuf),
    /// The file is no database any more, or a damaged one.
    #[error(
        "{path} is damaged ({source}). It holds {holds} and nothing else; the other files beside \
         it go on. Move it away, and {back}"
    )]
    Damaged {
        /// The file.
        path: PathBuf,
        /// What is lost with it.
        holds: &'static str,
        /// How to come by that again.
        back: &'static str,
        /// What SQLite says, or the event log.
        source: Box<dyn Error + Send + Sync>,
    },
    /// A newer tokenprobe gave the file a form this one would misread.
    #[error(
        "{0} was written by a newer tokenprobe, in a form this one does not know. \
         `cargo install --locked tokenprobe` installs the latest"
    )]
    Newer(PathBuf),
    /// Any other failure of SQLite.
    #[error("{path}: {source}")]
    Sqlite {
        /// The file.
        path: PathBuf,
        /// What SQLite says.
        source: Box<rusqlite::Error>,
    },
    /// Any other failure of the event log.
    #[error("{path}: {source}")]
    EventLog {
        /// The file.
        path: PathBuf,
        /// What the event log says.
        source: Box<dyn Error + Send + Sync>,
    },
    /// Something in the file, or something to be kept in it, is not of the form.
    #[error("{path}: {fault}")]
    Form {
        /// The file.
        path: PathBuf,
        /// What is wrong.
        fault: Box<Fault>,
    },
}

/// What goes wrong inside of a file, before it is said which file that is.
#[derive(Debug, thiserror::Error)]
pub enum Fault {
    /// SQLite failed.
    #[error("{0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Reading the ledger of JSON lines failed.
    #[error("reading the ledger {path} failed: {source}")]
    Old {
        /// The ledger.
        path: PathBuf,
        /// Why.
        source: io::Error,
    },
    /// A text is not JSON of the form.
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    /// A value is none of its kind.
    #[error("a value that is no {what}: {why}")]
    Value {
        /// The kind.
        what: &'static str,
        /// Why it is none.
        why: String,
    },
    /// A chart that is kept is refused by what always holds of one.
    #[error("the chart {name}: {why}")]
    Chart {
        /// Its name.
        name: String,
        /// Why.
        why: ChartRefused,
    },
    /// Prices that are kept are no table.
    #[error("{0}")]
    Prices(#[from] BrokenTable),
    /// The shipped chart is a part of the program, and is not kept.
    #[error("the chart that comes with tokenprobe is not kept")]
    Shipped,
}

/// What a file of the store holds, for whoever loses it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Loss {
    pub holds: &'static str,
    pub back: &'static str,
}

impl StoreFailed {
    /// The fault, with the file it is of.
    pub(crate) fn of(path: PathBuf, loss: Loss, fault: Fault) -> StoreFailed {
        let source = match fault {
            Fault::Sqlite(source) => source,
            fault @ (Fault::Old { .. }
            | Fault::Json(_)
            | Fault::Value { .. }
            | Fault::Chart { .. }
            | Fault::Prices(_)
            | Fault::Shipped) => {
                return StoreFailed::Form {
                    path,
                    fault: Box::new(fault),
                };
            }
        };
        match source.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => StoreFailed::Locked(path),
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => StoreFailed::Damaged {
                path,
                holds: loss.holds,
                back: loss.back,
                source: Box::new(source),
            },
            Some(_) | None => StoreFailed::Sqlite {
                path,
                source: Box::new(source),
            },
        }
    }
}
