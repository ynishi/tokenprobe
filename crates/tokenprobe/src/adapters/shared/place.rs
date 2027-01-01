//! Where a directory is, by names alone: the worktree it is in, and the repository. Whoever has a
//! directory of an agent asks here, so that the same directory names the same whatever gave it.
//!
//! ```text
//! a directory ─> worktree_in ─> the name after the last directory that holds worktrees
//!             ─> repo_of ─────> the repository whose directory holds it
//! a hook ─> Noticed + the branch of its directory + Repos ─> Sighting: names alone
//! ```
//!
//! A name of a worktree that is no word is left unsaid, and counted.

use std::path::Path;

use tokenprobe_core::domain::call::Site;
use tokenprobe_core::domain::seen::{Look, Say, Sighting, Stand};
use tokenprobe_core::domain::words::{BranchName, RepoName, SessionId, WorktreeName};

use crate::adapters::shared::hook::NotAnInput;
use crate::adapters::shared::repos::{Dir, Repos, is_separator};

/// The word the directories that hold worktrees have in their names.
pub(crate) const WORKTREES: &str = "worktrees";
/// The directories worktrees are kept in: the one a client makes them in, and the hidden one that
/// is a habit.
const HOLD_WORKTREES: [&str; 2] = [WORKTREES, ".worktrees"];

/// The name of the innermost worktree a directory is in, and where the name ends.
pub(crate) fn worktree_in(cwd: &str) -> Option<(&str, usize)> {
    let mut last = None;
    let mut before = "";
    let mut from = 0;
    for part in cwd.split(is_separator) {
        let end = from + part.len();
        if HOLD_WORKTREES.contains(&before) && !part.is_empty() {
            last = Some((part, end));
        }
        before = part;
        from = end + 1;
    }
    last
}

/// The repository a directory is in: that of the worktree, when it is in one.
pub(crate) fn repo_of<'a>(cwd: &str, repos: &'a Repos) -> Option<&'a RepoName> {
    let dir = match worktree_in(cwd) {
        Some((_, end)) => cwd.get(..end)?,
        None => cwd,
    };
    repos.holding(&Dir::absolute(dir)?)
}

/// The names of the worktree and of the repository a directory is in. A name of a worktree that is
/// no word is left out, and counted in `unused`.
pub(crate) fn site_of(directory: &str, repos: &Repos, unused: &mut u64) -> Site {
    let worktree = worktree_in(directory).and_then(|(name, _)| {
        let made = WorktreeName::new(name);
        if made.is_err() {
            *unused = unused.saturating_add(1);
        }
        made.ok()
    });
    Site {
        branch: None,
        worktree,
        repo: repo_of(directory, repos).cloned(),
    }
}

/// What a hook noticed of a place. It holds a directory, so it is not written anywhere.
pub struct Noticed {
    session: SessionId,
    look: Look,
    cwd: String,
}

impl Noticed {
    /// What a hook noticed of a place, of whichever agent it is: the names of a directory are told
    /// by one rule. Refused where the directory is not an absolute path.
    pub fn at(session: SessionId, look: Look, cwd: String) -> Result<Noticed, NotAnInput> {
        if Dir::absolute(&cwd).is_none() {
            return Err(NotAnInput);
        }
        Ok(Noticed { session, look, cwd })
    }

    /// Where it was noticed, to ask the branch of.
    pub fn directory(&self) -> &Path {
        Path::new(&self.cwd)
    }

    /// What was seen, by names alone. `unused` counts a name of a worktree that is no word: it is left
    /// unsaid.
    pub fn sighting(self, branch: Say<BranchName>, repos: &Repos, unused: &mut u64) -> Sighting {
        let worktree = match worktree_in(&self.cwd).map(|(name, _)| WorktreeName::new(name)) {
            None => Say::Isnt,
            Some(Ok(name)) => Say::Is(name),
            Some(Err(_)) => {
                *unused += 1;
                Say::Unsaid
            }
        };
        let repo = repo_of(&self.cwd, repos).cloned();
        Sighting {
            session: self.session,
            look: self.look,
            stand: Stand {
                branch,
                worktree,
                repo,
            },
        }
    }
}
