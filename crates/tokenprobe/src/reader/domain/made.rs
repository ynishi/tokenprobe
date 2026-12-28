//! What a record says a tool call made, in words of tokenprobe's own: an adapter
//! translates the provider's into these.
//!
//! The hash is the text the record gives, not checked here: the translation to
//! the core checks it, and counts one that is no hash.

/// How a commit came about, in the words of git.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HowMade {
    /// It is a new commit.
    New,
    /// It takes the place of one by amending it.
    Amended,
    /// It was picked from another.
    CherryPicked,
}

/// A commit a record names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadeCommit {
    /// Its hash, as the record gives it.
    pub hash: String,
    /// How it came about; `None` when the record does not say it in a word the
    /// adapter knows.
    pub how: Option<HowMade>,
}
