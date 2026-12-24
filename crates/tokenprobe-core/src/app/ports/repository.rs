//! The port of a local repository asked of a commit: whether it is there
//! (ADR-145).
//!
//! ```text
//! work place, a line naming a commit ──presence(commit)──> CommitLookup (Git)
//! ```
//!
//! An adapter answers what is there and decides nothing. One that cannot read
//! says so with [`Presence::Unreadable`] and its reason, and never answers
//! [`Presence::Missing`] for what it could not see.

use crate::domain::commit::{CommitHash, Presence};

/// What a local repository says of a commit. Reads only; sends nothing (REQ-35).
pub trait CommitLookup {
    /// Whether the repository has the commit.
    fn presence(&self, commit: &CommitHash) -> Presence;
}
