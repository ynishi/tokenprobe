//! The port of work statements: that a piece of work is done or dropped
//! (ADR-111).
//!
//! ```text
//! work say          ──put_statement──> StatementStore   a statement, under the name of its
//!                                                       work and the statement it follows
//! work status, export ──statements──>                   every statement read, and the files
//!                                                       that could not be, by work's name
//!                   ──work_name─────>                   the name of a work's directory
//! ```
//!
//! Invariants:
//!
//! - A store never compares and never decides: it gives back what is under a
//!   name. Whether a statement is accepted, and whether the statements of a
//!   piece of work are one chain, are the domain's
//!   ([`crate::domain::work::CheckedStatement`],
//!   [`crate::domain::work::WorkStatements`]): a store is given only a
//!   statement the domain accepted.
//! - Every file is written once under its name and never changed (ADR-38): a
//!   put that finds the name taken returns what is there and writes nothing.
//! - A statement file that cannot be read is returned with the name of the
//!   directory it is in, which is its work's name, so that the work it belongs
//!   to can be told ([`StatementStore::work_name`]); the store does not turn the
//!   name back into a work.
//! - A ledger with no statement gives empty values, never an error.
//!
//! # Errors
//!
//! The store fails with [`StoreError`]; see [`super`].

use super::{AdapterId, PutOutcome, StoreError};
use crate::domain::uncounted::DamagedFile;
use crate::domain::work::{CheckedStatement, KeptWorkStatement, WorkId};

/// The statements a read found, and the statement files it could not read,
/// each with the name of the directory it is in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundStatements {
    /// Every statement read, with its key.
    pub kept: Vec<KeptWorkStatement>,
    /// Every statement file that could not be read, with the name of its
    /// work's directory ([`StatementStore::work_name`]).
    pub unread: Vec<(String, DamagedFile)>,
}

/// The keeper of work statements, each written once and never changed.
///
/// The first statement a ledger keeps raises the ledger's format before it is
/// made; when that cannot be done nothing is written.
pub trait StatementStore {
    /// Keeps the statement `checked` holds under the name of its work and the
    /// statement it follows; when the name is taken, returns the one kept there
    /// and leaves it as it is.
    fn put_statement(
        &self,
        checked: &CheckedStatement,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptWorkStatement>, StoreError>;

    /// Every statement kept, each with its key and checked to be under the
    /// name its work and the statement it follows give, and every statement
    /// file that could not be read, by the name of its work's directory.
    /// Whether they make one chain for each piece of work is not the store's
    /// to say.
    fn statements(&self) -> Result<FoundStatements, StoreError>;

    /// The name of the directory the statements of `work` are kept in: what
    /// [`FoundStatements::unread`] names a file that could not be read by.
    fn work_name(&self, work: &WorkId) -> String;
}
