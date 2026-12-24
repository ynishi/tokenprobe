//! Whether a local repository has a commit, asked of `git` (ADR-145).
//!
//! ```text
//! presence(commit)   rev-parse --verify --quiet --end-of-options <commit>^{commit}
//!                      ended well ─> Present   found none ─> Missing
//!                      anything else ─> Unreadable, with why
//! ```
//!
//! The process runs in the repository's directory in the C locale and takes no
//! optional lock, after the variables that would send git to another repository
//! are removed ([`super::run::scrub`]). It is given a budget to end; one that has
//! not ended by then is ended, and the answer is that the repository could not be
//! read. Nothing is written and nothing is sent: git reads the local repository
//! only (REQ-35).
//!
//! What the commit's message, author or other content is, is never read into
//! any value.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::app::ports::repository::CommitLookup;
use crate::domain::commit::{CommitHash, Presence};

use super::run::{Finished, Stopped, run_within, scrub};

/// The commits of one local repository.
#[derive(Debug, Clone)]
pub struct GitCommits {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    dir: PathBuf,
    budget: Duration,
}

impl GitCommits {
    /// How long git is given to end.
    pub const DEFAULT_BUDGET: Duration = Duration::from_secs(10);

    /// The commits of the repository at `dir`, with `git` found on the `PATH`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_env("git", Vec::new(), dir)
    }

    /// The same, asked of `program` with `env` added to the environment. The
    /// variables that would send git to another repository are removed after
    /// `env` is added.
    pub fn with_env(
        program: impl AsRef<Path>,
        env: Vec<(OsString, OsString)>,
        dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            program: program.as_ref().to_owned(),
            env,
            dir: dir.into(),
            budget: Self::DEFAULT_BUDGET,
        }
    }

    /// The same, with git given `budget` to end.
    #[must_use]
    pub fn with_budget(mut self, budget: Duration) -> Self {
        self.budget = budget;
        self
    }
}

impl CommitLookup for GitCommits {
    fn presence(&self, commit: &CommitHash) -> Presence {
        let mut command = Command::new(&self.program);
        command
            .current_dir(&self.dir)
            .envs(self.env.iter().map(|(name, value)| (name, value)));
        scrub(&mut command);
        command
            .env("LC_ALL", "C")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args(["rev-parse", "--verify", "--quiet", "--end-of-options"])
            .arg(format!("{}^{{commit}}", commit.as_str()));
        match run_within(command, Instant::now().checked_add(self.budget), None) {
            Ok(finished) => match finished.status.code() {
                Some(0) => Presence::Present,
                Some(1) => Presence::Missing,
                _ => Presence::Unreadable(failed(&finished)),
            },
            Err(Stopped::NotStarted(error)) => {
                Presence::Unreadable(format!("git could not be started: {error}"))
            }
            Err(Stopped::Failed(error)) => {
                Presence::Unreadable(format!("git rev-parse could not be read: {error}"))
            }
            Err(Stopped::TimedOut) => Presence::Unreadable(format!(
                "git rev-parse did not answer within {:?}",
                self.budget
            )),
        }
    }
}

/// Why a git that ended otherwise than expected is not an answer.
fn failed(finished: &Finished) -> String {
    let stderr = String::from_utf8_lossy(&finished.stderr);
    let first = stderr.lines().next().unwrap_or("").trim();
    match finished.status.code() {
        Some(code) if first.is_empty() => format!("git rev-parse ended with {code}"),
        Some(code) => format!("git rev-parse ended with {code}: {first}"),
        None => "git rev-parse was ended by a signal".to_owned(),
    }
}
