//! The ports of pieces of work: where work marks and prompt stamps are kept,
//! how the worktree of a directory is told, and what the agent's environment
//! says of work (ADR-106).
//!
//! ```text
//! app::work ──> WorkStore        put_mark, marks, put_stamp, stamps
//!           ──> Worktrees        the worktree of a directory, as a name
//!           ──> ProcessWork      the variable of the agent's environment
//! ```
//!
//! Invariants:
//!
//! - A store never compares and never decides: it gives back what is under a
//!   name. Whether a mark is accepted, what a stamp says and whether two of one
//!   name are the same are the domain's ([`crate::domain::work`]).
//! - A worktree is handed over as a name ([`WorktreeRef`]) and never as a path.
//!
//! # Errors
//!
//! The stores fail with [`StoreError`], the worktree with [`RepositoryError`];
//! see [`super`] and [`super::hook`].

use super::hook::{RepositoryError, WorkingDir};
use super::{AdapterId, Found, PutOutcome, StoreError};
use crate::domain::work::{
    CheckedMark, KeptWorkMark, PromptStamp, VariableSeen, WorkMarkKey, WorktreeRef,
};

/// The keeper of work marks and prompt stamps, each written once and never
/// changed (ADR-38).
pub trait WorkStore {
    /// Keeps `mark` under the name of its scope and the mark it follows; when
    /// the name is taken, returns the one kept there and leaves it as it is.
    ///
    /// The first work mark a ledger keeps raises the ledger's format before the
    /// file is made; when that cannot be done nothing is written.
    fn put_mark(
        &self,
        mark: &CheckedMark,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptWorkMark>, StoreError>;

    /// Every work mark kept, each with its key and checked to be under the name
    /// its scope and the mark it follows give, and the files that could not be
    /// read. Whether they make one chain for each scope is not the store's to
    /// say.
    fn marks(&self) -> Result<Found<KeptWorkMark>, StoreError>;

    /// Where the mark named `key` is kept, as a damaged file of
    /// [`WorkStore::marks`] names it, whether or not it is there.
    fn mark_location(&self, key: &WorkMarkKey) -> String;

    /// Keeps `stamp` under the name of its prompt; when the name is taken,
    /// returns the one kept there and leaves it as it is.
    ///
    /// The first stamp a ledger keeps raises the ledger's format before the file
    /// is made; when that cannot be done nothing is written.
    fn put_stamp(
        &self,
        stamp: &PromptStamp,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<PromptStamp>, StoreError>;

    /// Every stamp kept, each checked to be under the name its prompt gives, and
    /// the files that could not be read.
    fn stamps(&self) -> Result<Found<PromptStamp>, StoreError>;
}

/// The teller of the worktree a directory is in: an adapter, the one place the
/// version control system's words are known.
pub trait Worktrees {
    /// The worktree `dir` is in, as a name; none when `dir` is in no worktree.
    ///
    /// # Errors
    ///
    /// [`RepositoryError`]: the repository could not be asked.
    fn worktree_of(&self, dir: &WorkingDir) -> Result<Option<WorktreeRef>, RepositoryError>;
}

/// The reader of the variable of the agent's environment that names work.
pub trait ProcessWork {
    /// What the variable says.
    fn work(&self) -> VariableSeen;
}
