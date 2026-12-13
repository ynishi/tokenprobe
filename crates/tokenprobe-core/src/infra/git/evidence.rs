//! Outcome evidence from a local repository, read with `git` (REQ-18, REQ-21,
//! REQ-35; ADR-16, ADR-81).
//!
//! ```text
//! presence(commit)          rev-parse --verify --quiet <commit>^{commit}
//!                             0 -> Present   1 -> Missing   else -> Unreadable
//! the ref named in full     show-ref --verify --quiet <ref>
//!                             0 -> there   1 -> Unreadable: no such ref   else -> Unreadable
//!                           rev-parse --verify --quiet --end-of-options <ref>^{commit}
//!                             the full hash of its commit, else -> Unreadable
//! reachable(commit, ref)    merge-base --is-ancestor <commit> <hash of the ref>
//!                             0 -> Holds(record)   1 -> DoesNotHold   else -> Unreadable
//! reachable(commit, prefix) for-each-ref --contains <commit> --format=%(refname)
//!                             a name starting with the prefix -> Holds(record)
//! reverted(commit, ref)     log --format=%H --fixed-strings
//!                               --grep="This reverts commit <commit>"
//!                               --end-of-options <hash of the ref>
//!                             a commit listed -> Holds(estimate)   none -> DoesNotHold
//! ```
//!
//! Every process runs in the repository's directory with `LC_ALL=C` and
//! `GIT_OPTIONAL_LOCKS=0`, after the variables that would send git to another
//! repository are removed ([`super::run::scrub`]). Each is given
//! [`GitEvidence::DEFAULT_BUDGET`], or what [`GitEvidence::with_budget`] sets, to
//! end; one that has not ended by then is ended, and its answer is evidence that
//! could not be read, `git <step> did not answer within <budget>`. Nothing is
//! written and nothing is sent: git reads the local repository only (REQ-35).
//!
//! A ref the definition names is looked up as the ref of that full name and
//! nothing else (`show-ref --verify`): `rev-parse` would also take
//! `refs/heads/<name>` for a `<name>` that is not there, and read selectors such
//! as `@{…}`. Once found, the ref is turned into the full hash of its commit, and
//! that hash, not the name, is what `merge-base` and `log` are given.
//!
//! A ref the definition names that the repository does not have is evidence that
//! could not be read, not evidence that the commit is not there: a misspelt ref
//! would otherwise make every commit fall to a later row (ADR-81).
//!
//! A revert is read from the words `git revert` writes, `This reverts commit
//! <full hash>.`: words a user can change or leave out, so a revert found this
//! way is an estimate, and one whose words were changed is not found (REQ-21).
//! A commit reachable from the ref is a record: the graph of commits is what git
//! keeps.
//!
//! What the commit's message, author or other content is, is never read into
//! any value: only full hashes and ref names are.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::app::ports::outcome::RepositoryEvidence;
use crate::domain::commit::{CommitHash, ObjectHash};
use crate::domain::link::evidence::Strength;
use crate::domain::outcome::{Answer, Presence, RefName, RefTarget};

use super::run::{Finished, Stopped, run_within, scrub};

/// The reader of outcome evidence from one local repository.
#[derive(Debug, Clone)]
pub struct GitEvidence {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    dir: PathBuf,
    budget: Duration,
}

/// What a git that ended by itself printed.
struct Output {
    /// The exit code; none when it was ended by a signal.
    code: Option<i32>,
    /// What it wrote to standard output.
    stdout: Vec<u8>,
    /// What it wrote to standard error.
    stderr: Vec<u8>,
}

impl GitEvidence {
    /// How long each git is given to end when nothing else is set.
    pub const DEFAULT_BUDGET: Duration = Duration::from_secs(10);

    /// The reader of the repository at `dir`, with `git` found on the `PATH`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_env("git", Vec::<(OsString, OsString)>::new(), dir)
    }

    /// The reader that runs `program` with `env` added to the environment. The
    /// variables that point git at another repository or configuration are
    /// removed after `env` is added, as for every git this module starts.
    pub fn with_env<P, I, K, V>(program: P, env: I, dir: impl Into<PathBuf>) -> Self
    where
        P: Into<PathBuf>,
        I: IntoIterator<Item = (K, V)>,
        K: Into<OsString>,
        V: Into<OsString>,
    {
        Self {
            program: program.into(),
            env: env
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            dir: dir.into(),
            budget: Self::DEFAULT_BUDGET,
        }
    }

    /// The same reader, giving each git `budget` to end.
    #[must_use]
    pub fn with_budget(mut self, budget: Duration) -> Self {
        self.budget = budget;
        self
    }

    /// Runs git with `args`; the reason when it did not end by itself.
    fn git(&self, args: &[&str]) -> Result<Output, String> {
        let mut command = Command::new(&self.program);
        command
            .current_dir(&self.dir)
            .envs(self.env.iter().cloned());
        scrub(&mut command);
        command
            .env("LC_ALL", "C")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args(args);
        let what = args.first().copied().unwrap_or_default();
        match run_within(command, Instant::now().checked_add(self.budget), None) {
            Ok(Finished {
                status,
                stdout,
                stderr,
            }) => Ok(Output {
                code: status.code(),
                stdout,
                stderr,
            }),
            Err(Stopped::NotStarted(error)) => Err(format!("git could not be started: {error}")),
            Err(Stopped::Failed(error)) => Err(format!("git {what} could not be read: {error}")),
            Err(Stopped::TimedOut) => Err(format!(
                "git {what} did not answer within {:?}",
                self.budget
            )),
        }
    }

    /// Why a process that ended otherwise than expected is not an answer.
    fn failed(what: &str, output: &Output) -> String {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first = stderr.lines().next().unwrap_or("").trim();
        match output.code {
            Some(code) if first.is_empty() => format!("git {what} ended with {code}"),
            Some(code) => format!("git {what} ended with {code}: {first}"),
            None => format!("git {what} was ended by a signal"),
        }
    }

    /// The full hash of the commit the ref named `reference` points to; the
    /// reason when the repository has no ref of exactly that name, or it names
    /// no commit.
    fn commit_of(&self, reference: &RefName) -> Result<CommitHash, String> {
        let name = reference.as_str();
        let output = self.git(&["show-ref", "--verify", "--quiet", name])?;
        match output.code {
            Some(0) => {}
            Some(1) => return Err(format!("the repository has no ref {name}")),
            _ => return Err(Self::failed("show-ref", &output)),
        }
        let object = format!("{name}^{{commit}}");
        let output = self.git(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &object,
        ])?;
        match output.code {
            Some(0) => {}
            Some(1) => return Err(format!("the ref {name} does not point to a commit")),
            _ => return Err(Self::failed("rev-parse", &output)),
        }
        let printed = String::from_utf8_lossy(&output.stdout);
        ObjectHash::try_from(printed.trim_end())
            .map(CommitHash::from_object)
            .map_err(|_| {
                format!("git rev-parse did not print the full hash of the commit of {name}")
            })
    }
}

impl RepositoryEvidence for GitEvidence {
    fn presence(&self, commit: &CommitHash) -> Presence {
        let object = format!("{}^{{commit}}", commit.as_str());
        match self.git(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &object,
        ]) {
            Err(reason) => Presence::Unreadable(reason),
            Ok(output) if output.code == Some(0) => Presence::Present,
            Ok(output) if output.code == Some(1) => Presence::Missing,
            Ok(output) => Presence::Unreadable(Self::failed("rev-parse", &output)),
        }
    }

    fn reachable(&self, commit: &CommitHash, target: &RefTarget) -> Answer {
        match target {
            RefTarget::Exact(reference) => {
                let tip = match self.commit_of(reference) {
                    Ok(tip) => tip,
                    Err(reason) => return Answer::Unreadable(reason),
                };
                match self.git(&["merge-base", "--is-ancestor", commit.as_str(), tip.as_str()]) {
                    Err(reason) => Answer::Unreadable(reason),
                    Ok(output) if output.code == Some(0) => Answer::Holds(Strength::Record),
                    Ok(output) if output.code == Some(1) => Answer::DoesNotHold,
                    Ok(output) => Answer::Unreadable(Self::failed("merge-base", &output)),
                }
            }
            RefTarget::Prefix(prefix) => {
                match self.git(&[
                    "for-each-ref",
                    "--contains",
                    commit.as_str(),
                    "--format=%(refname)",
                ]) {
                    Err(reason) => Answer::Unreadable(reason),
                    Ok(output) if output.code == Some(0) => {
                        let names = String::from_utf8_lossy(&output.stdout);
                        if names.lines().any(|name| prefix.starts(name)) {
                            Answer::Holds(Strength::Record)
                        } else {
                            Answer::DoesNotHold
                        }
                    }
                    Ok(output) => Answer::Unreadable(Self::failed("for-each-ref", &output)),
                }
            }
        }
    }

    fn reverted(&self, commit: &CommitHash, reference: &RefName) -> Answer {
        let tip = match self.commit_of(reference) {
            Ok(tip) => tip,
            Err(reason) => return Answer::Unreadable(reason),
        };
        let words = format!("--grep=This reverts commit {}", commit.as_str());
        match self.git(&[
            "log",
            "--format=%H",
            "--fixed-strings",
            &words,
            "--end-of-options",
            tip.as_str(),
        ]) {
            Err(reason) => Answer::Unreadable(reason),
            Ok(output) if output.code == Some(0) => {
                if output.stdout.iter().any(|byte| !byte.is_ascii_whitespace()) {
                    Answer::Holds(Strength::Estimate)
                } else {
                    Answer::DoesNotHold
                }
            }
            Ok(output) => Answer::Unreadable(Self::failed("log", &output)),
        }
    }
}
