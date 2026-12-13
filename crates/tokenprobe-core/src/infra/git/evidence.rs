//! Outcome evidence from a local repository, read with `git` (REQ-18, REQ-21,
//! REQ-35; ADR-16, ADR-81).
//!
//! ```text
//! presence(commit)          rev-parse --verify --quiet <commit>^{commit}
//!                             0 -> Present   1 -> Missing   else -> Unreadable
//! reachable(commit, ref)    rev-parse --verify --quiet <ref>     (1 -> Unreadable: no such ref)
//!                           merge-base --is-ancestor <commit> <ref>
//!                             0 -> Holds(record)   1 -> DoesNotHold   else -> Unreadable
//! reachable(commit, prefix) for-each-ref --contains <commit> --format=%(refname)
//!                             a name starting with the prefix -> Holds(record)
//! reverted(commit, ref)     rev-parse --verify --quiet <ref>
//!                           log --format=%H --fixed-strings
//!                               --grep="This reverts commit <commit>" <ref>
//!                             a commit listed -> Holds(estimate)   none -> DoesNotHold
//! ```
//!
//! Every process runs in the repository's directory with `LC_ALL=C` and
//! `GIT_OPTIONAL_LOCKS=0`, after the variables that would send git to another
//! repository are removed ([`super::run::scrub`]). Nothing is written and nothing
//! is sent: git reads the local repository only (REQ-35).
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
use std::process::{Command, Output};

use crate::app::ports::outcome::RepositoryEvidence;
use crate::domain::commit::CommitHash;
use crate::domain::link::evidence::Strength;
use crate::domain::outcome::{Answer, Presence, RefName, RefTarget};

use super::run::scrub;

/// The reader of outcome evidence from one local repository.
#[derive(Debug, Clone)]
pub struct GitEvidence {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    dir: PathBuf,
}

impl GitEvidence {
    /// The reader of the repository at `dir`, with `git` found on the `PATH`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_env("git", Vec::<(OsString, OsString)>::new(), dir)
    }

    /// The reader that runs `program` with `env` added to the environment. The
    /// variables [`super::run::scrub`] removes are removed after `env` is added.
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
        }
    }

    fn git(&self, args: &[&str]) -> Result<Output, String> {
        let mut command = Command::new(&self.program);
        command.current_dir(&self.dir).envs(self.env.iter().cloned());
        scrub(&mut command);
        command
            .env("LC_ALL", "C")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args(args);
        command
            .output()
            .map_err(|error| format!("git could not be started: {error}"))
    }

    /// Why a process that ended otherwise than expected is not an answer.
    fn failed(what: &str, output: &Output) -> String {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first = stderr.lines().next().unwrap_or("").trim();
        match output.status.code() {
            Some(code) if first.is_empty() => format!("git {what} ended with {code}"),
            Some(code) => format!("git {what} ended with {code}: {first}"),
            None => format!("git {what} was ended by a signal"),
        }
    }

    /// `None` when `reference` is there, the reason otherwise.
    fn missing_ref(&self, reference: &str) -> Option<String> {
        match self.git(&["rev-parse", "--verify", "--quiet", reference]) {
            Err(reason) => Some(reason),
            Ok(output) if output.status.success() => None,
            Ok(output) if output.status.code() == Some(1) => {
                Some(format!("the repository has no ref {reference}"))
            }
            Ok(output) => Some(Self::failed("rev-parse", &output)),
        }
    }
}

impl RepositoryEvidence for GitEvidence {
    fn presence(&self, commit: &CommitHash) -> Presence {
        let object = format!("{}^{{commit}}", commit.as_str());
        match self.git(&["rev-parse", "--verify", "--quiet", &object]) {
            Err(reason) => Presence::Unreadable(reason),
            Ok(output) if output.status.success() => Presence::Present,
            Ok(output) if output.status.code() == Some(1) => Presence::Missing,
            Ok(output) => Presence::Unreadable(Self::failed("rev-parse", &output)),
        }
    }

    fn reachable(&self, commit: &CommitHash, target: &RefTarget) -> Answer {
        match target {
            RefTarget::Exact(reference) => {
                if let Some(reason) = self.missing_ref(reference.as_str()) {
                    return Answer::Unreadable(reason);
                }
                match self.git(&[
                    "merge-base",
                    "--is-ancestor",
                    commit.as_str(),
                    reference.as_str(),
                ]) {
                    Err(reason) => Answer::Unreadable(reason),
                    Ok(output) if output.status.success() => Answer::Holds(Strength::Record),
                    Ok(output) if output.status.code() == Some(1) => Answer::DoesNotHold,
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
                    Ok(output) if output.status.success() => {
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
        if let Some(reason) = self.missing_ref(reference.as_str()) {
            return Answer::Unreadable(reason);
        }
        let words = format!("--grep=This reverts commit {}", commit.as_str());
        match self.git(&[
            "log",
            "--format=%H",
            "--fixed-strings",
            &words,
            reference.as_str(),
        ]) {
            Err(reason) => Answer::Unreadable(reason),
            Ok(output) if output.status.success() => {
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
