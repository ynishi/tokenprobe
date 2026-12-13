//! The ports of outcome evidence: what a repository and a hosting service say of
//! a commit, as the domain's answers (REQ-18, REQ-21, REQ-35; ADR-28, ADR-81).
//!
//! ```text
//! Definition::judge ── presence(commit) ──────────────> RepositoryEvidence (Git)
//!                  └── ask(commit, condition)
//!                        Reachable(target) ──reachable──> RepositoryEvidence (Git)
//!                        Reverted(ref)     ──reverted───> RepositoryEvidence (Git)
//!                        PullRequest(state) ─pull_request> PullRequestEvidence (GitHub),
//!                                                          or Answer::Off when it is not
//!                                                          turned on
//! ```
//!
//! An adapter answers what is there and decides nothing: which state a commit
//! gets is the definition's. An adapter that cannot read says so with
//! [`Answer::Unreadable`] and its reason, and never answers
//! [`Answer::DoesNotHold`] for what it could not see: a later row would then
//! decide (ADR-81).

use crate::domain::commit::CommitHash;
use crate::domain::outcome::{Answer, Presence, PullRequestState, RefName, RefTarget};

/// What a local repository says of a commit. Reads only; sends nothing (REQ-35).
pub trait RepositoryEvidence {
    /// Whether the repository has the commit.
    fn presence(&self, commit: &CommitHash) -> Presence;

    /// Whether the commit is reachable from the target: a record, the graph of
    /// commits being what git keeps.
    fn reachable(&self, commit: &CommitHash, target: &RefTarget) -> Answer;

    /// Whether a revert of the commit is reachable from the ref.
    fn reverted(&self, commit: &CommitHash, reference: &RefName) -> Answer;
}

/// What a hosting service says of the pull request a commit belongs to. Turned
/// on by the user only; with it off nothing is asked (REQ-35).
pub trait PullRequestEvidence {
    /// Whether the pull request the commit belongs to, followed as ADR-28 decides,
    /// is in `state`.
    fn pull_request(&self, commit: &CommitHash, state: PullRequestState) -> Answer;
}
