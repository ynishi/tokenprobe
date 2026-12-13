//! Starting `git`: the one place a process is made, kept to one deadline, and
//! told as a [`RepositoryError`] when it does not answer.
//!
//! [`run_within`] is the part that waits for a process and ends it at its
//! deadline. The hook's [`Runner`] goes through it, and so do the readers of
//! outcome evidence, `super::evidence` for `git` and `crate::infra::github` for
//! `gh`, each with a deadline of its own for each process.
//!
//! Every process runs in the hook's working directory with `LC_ALL=C` (so that
//! what it prints on standard error has fixed words) and `GIT_OPTIONAL_LOCKS=0`
//! (so that reading takes no lock), after [`scrub`] has removed what the hook
//! inherited that would send git to another repository or change what it prints.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::app::ports::hook::{RepositoryError, RepositoryStep};

/// How often a running process is looked at.
const POLL: Duration = Duration::from_millis(10);

/// How long a process that ended is waited for to hand over what it printed, past
/// the deadline, so that one that ended at its edge is not taken for a timeout.
const GRACE: Duration = Duration::from_millis(50);

/// The sentence of the refusal when the hook's directory is not there.
pub(super) const NO_WORKING_DIR: &str = "the hook's working directory is not there";

/// The sentence of the refusal when the hook's directory cannot be examined.
const WORKING_DIR_UNREADABLE: &str = "the hook's working directory cannot be read";

/// The names that are removed from the environment of every process: what moves
/// git to another repository, what adds settings, and what changes what it prints.
const SCRUBBED: [&str; 10] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
];

/// The beginnings of names that are removed too. `GIT_CONFIG_GLOBAL` and
/// `GIT_CONFIG_NOSYSTEM` begin with none of them: they say where settings are
/// read from, which is a decision of the user.
const SCRUBBED_PREFIXES: [&str; 3] = ["GIT_CONFIG_KEY_", "GIT_CONFIG_VALUE_", "GIT_TRACE"];

/// Whether `name` is removed from the environment of a process.
fn is_scrubbed(name: &str) -> bool {
    SCRUBBED.contains(&name)
        || SCRUBBED_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// Removes from `command` the variables it would inherit, and the ones set on it,
/// that [`is_scrubbed`] names. The one list; production and tests go through it.
pub(super) fn scrub(command: &mut Command) {
    let set: Vec<OsString> = command
        .get_envs()
        .map(|(name, _)| name.to_owned())
        .collect();
    let inherited = std::env::vars_os().map(|(name, _)| name);
    for name in inherited.chain(set) {
        if name.to_str().is_some_and(is_scrubbed) {
            command.env_remove(&name);
        }
    }
}

/// What a process printed, when it ended by itself.
pub(super) struct Ran {
    /// The exit code.
    pub(super) code: i32,
    /// What it wrote to standard output.
    pub(super) stdout: Vec<u8>,
    /// What it wrote to standard error.
    pub(super) stderr: String,
}

impl Ran {
    /// Itself when the process exited with 0; else the refusal `git exited with
    /// status N: <the first line of what it said>`, which is shown and never kept.
    pub(super) fn success(self, step: RepositoryStep) -> Result<Ran, RepositoryError> {
        if self.code == 0 {
            return Ok(self);
        }
        let said = self.stderr.lines().next().unwrap_or_default();
        Err(refused(
            step,
            format!("git exited with status {}: {said}", self.code),
        ))
    }

    /// What it wrote to standard output, as text.
    pub(super) fn stdout_text(&self, step: RepositoryStep) -> Result<&str, RepositoryError> {
        std::str::from_utf8(&self.stdout)
            .map_err(|_| unexpected(step, "git printed text that is not UTF-8"))
    }
}

/// The repository was asked and refused.
pub(super) fn refused(step: RepositoryStep, reason: impl Into<String>) -> RepositoryError {
    RepositoryError::Refused {
        step,
        reason: reason.into(),
    }
}

/// The repository answered in a form that is not understood.
pub(super) fn unexpected(step: RepositoryStep, reason: impl Into<String>) -> RepositoryError {
    RepositoryError::Unexpected {
        step,
        reason: reason.into(),
    }
}

/// The means of asking the repository could not be used.
fn unreachable(step: RepositoryStep, source: io::Error) -> RepositoryError {
    RepositoryError::Unreachable { step, source }
}

/// What can be told of the hook's working directory.
enum DirState {
    /// A directory that can be entered.
    There,
    /// Nothing, or something that is not a directory.
    Gone,
    /// It could not be examined: it or a directory above it cannot be searched.
    Unreadable,
}

/// What `dir` is. It is examined as `dir/.`, which needs the right to search it,
/// as entering it does.
fn dir_state(dir: &Path) -> DirState {
    match fs::metadata(dir.join(".")) {
        Ok(metadata) if metadata.is_dir() => DirState::There,
        Ok(_) => DirState::Gone,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            DirState::Gone
        }
        Err(_) => DirState::Unreadable,
    }
}

/// The refusal for a working directory that cannot be entered; none for one that
/// can.
fn refusal_of(step: RepositoryStep, dir: &Path) -> Option<RepositoryError> {
    match dir_state(dir) {
        DirState::There => None,
        DirState::Gone => Some(refused(step, NO_WORKING_DIR)),
        DirState::Unreadable => Some(refused(step, WORKING_DIR_UNREADABLE)),
    }
}

/// How git is started, and the one deadline of the hook it is started for.
///
/// Each process waits for what is left of the deadline and no longer. Once the
/// deadline has passed, nothing is started.
pub(super) struct Runner {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    deadline: Option<Instant>,
    timed_out: Cell<bool>,
}

impl Runner {
    /// The runner of a hook that began at `started` and may wait `budget`.
    pub(super) fn new(
        program: PathBuf,
        env: Vec<(OsString, OsString)>,
        started: Instant,
        budget: Duration,
    ) -> Self {
        Self {
            program,
            env,
            deadline: started.checked_add(budget),
            timed_out: Cell::new(false),
        }
    }

    /// What is left of the deadline; none when there is no end to it.
    fn left(&self) -> Option<Duration> {
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
    }

    /// The deadline is passed: remembered, so that nothing is started after it.
    fn time_is_up(&self, step: RepositoryStep) -> RepositoryError {
        self.timed_out.set(true);
        unreachable(step, io::Error::from(io::ErrorKind::TimedOut))
    }

    /// Runs `git` with `args` in `dir`.
    pub(super) fn run(
        &self,
        step: RepositoryStep,
        dir: &Path,
        args: &[&str],
    ) -> Result<Ran, RepositoryError> {
        self.run_with(step, dir, args, &[], None)
    }

    /// Runs `git` with `args` in `dir`, with `env` set and `stdin` written to it.
    pub(super) fn run_with(
        &self,
        step: RepositoryStep,
        dir: &Path,
        args: &[&str],
        env: &[(&str, &str)],
        stdin: Option<&[u8]>,
    ) -> Result<Ran, RepositoryError> {
        if self.timed_out.get() || self.left() == Some(Duration::ZERO) {
            return Err(self.time_is_up(step));
        }
        if let Some(refusal) = refusal_of(step, dir) {
            return Err(refusal);
        }

        let mut command = Command::new(&self.program);
        command.args(args).current_dir(dir);
        for (name, value) in &self.env {
            command.env(name, value);
        }
        for (name, value) in env {
            command.env(name, value);
        }
        command.env("LC_ALL", "C").env("GIT_OPTIONAL_LOCKS", "0");
        scrub(&mut command);

        let finished = match run_within(command, self.deadline, stdin) {
            Ok(finished) => finished,
            Err(Stopped::NotStarted(source)) => {
                // The directory can go, or stop being searchable, between the
                // check and the start; the program is at fault only when it did not.
                if matches!(
                    source.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                ) && let Some(refusal) = refusal_of(step, dir)
                {
                    return Err(refusal);
                }
                return Err(unreachable(step, source));
            }
            Err(Stopped::Failed(source)) => return Err(unreachable(step, source)),
            Err(Stopped::TimedOut) => return Err(self.time_is_up(step)),
        };
        let Some(code) = finished.status.code() else {
            return Err(refused(step, "git was ended by a signal"));
        };
        Ok(Ran {
            code,
            stdout: finished.stdout,
            stderr: String::from_utf8_lossy(&finished.stderr).into_owned(),
        })
    }
}

/// What a process run by [`run_within`] printed, when it ended by itself.
pub(crate) struct Finished {
    /// How it ended.
    pub(crate) status: ExitStatus,
    /// What it wrote to standard output.
    pub(crate) stdout: Vec<u8>,
    /// What it wrote to standard error.
    pub(crate) stderr: Vec<u8>,
}

/// Why a process run by [`run_within`] gave no [`Finished`].
#[derive(Debug)]
pub(crate) enum Stopped {
    /// It could not be started.
    NotStarted(io::Error),
    /// It was started, and could not be waited for or its pipes read.
    Failed(io::Error),
    /// It did not end, or hand over what it printed, by the deadline: it was
    /// ended, or was never started because the deadline had already passed.
    TimedOut,
}

/// Runs `command` to its end, or until `deadline`, with `stdin` written to it,
/// and what it prints on standard output and error read. The one place a
/// process is waited for: the hook's [`Runner`] and the readers of outcome
/// evidence go through it. A process still running at the deadline is ended
/// and collected; none is left behind. With no deadline, it is waited for as
/// long as it runs.
///
/// The caller sets the program, the arguments, the directory and the
/// environment; standard input, output and error are set here.
pub(crate) fn run_within(
    mut command: Command,
    deadline: Option<Instant>,
    stdin: Option<&[u8]>,
) -> Result<Finished, Stopped> {
    let left = || deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
    if left() == Some(Duration::ZERO) {
        return Err(Stopped::TimedOut);
    }
    command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command.spawn().map_err(Stopped::NotStarted)?;

    // Standard output and error are read while the process runs, so that
    // neither fills its pipe and stops it.
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let input = input.to_vec();
        thread::spawn(move || {
            // The process may end without reading: its answer says why.
            drop(pipe.write_all(&input));
        });
    }

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(source) => {
                end(&mut child);
                return Err(Stopped::Failed(source));
            }
        }
        let remaining = left();
        if remaining == Some(Duration::ZERO) {
            end(&mut child);
            return Err(Stopped::TimedOut);
        }
        thread::sleep(remaining.map_or(POLL, |remaining| remaining.min(POLL)));
    };

    // What a reader of a pipe read, within what is left of the deadline and a
    // short grace: a process that ended while another one it started holds the
    // pipe open is not waited for past it.
    let collect = |pipe: &mpsc::Receiver<io::Result<Vec<u8>>>| {
        let received = match left() {
            Some(left) => pipe.recv_timeout(left + GRACE).ok(),
            None => pipe.recv().ok(),
        };
        match received {
            Some(Ok(bytes)) => Ok(bytes),
            Some(Err(source)) => Err(Stopped::Failed(source)),
            None => Err(Stopped::TimedOut),
        }
    };
    let stdout = collect(&stdout)?;
    let stderr = collect(&stderr)?;
    Ok(Finished {
        status,
        stdout,
        stderr,
    })
}

/// Ends a process and collects it, so that none is left behind.
fn end(child: &mut std::process::Child) {
    // A process that ended by itself first cannot be killed; collecting it is
    // still right.
    drop(child.kill());
    drop(child.wait());
}

/// Reads a pipe to its end on a thread of its own and sends what it read.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> mpsc::Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = match pipe {
            Some(mut pipe) => pipe.read_to_end(&mut bytes).map(|_| bytes),
            None => Ok(bytes),
        };
        // The receiver is gone when the hook gave up waiting.
        drop(sender.send(read));
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value_of(command: &Command, name: &str) -> Option<Option<OsString>> {
        command
            .get_envs()
            .find(|(set, _)| *set == name)
            .map(|(_, value)| value.map(ToOwned::to_owned))
    }

    #[test]
    fn scrub_removes_what_moves_git_or_changes_what_it_prints() {
        let mut command = Command::new("git");
        // The names of the list, and one example for each beginning.
        let removed: Vec<&str> = SCRUBBED
            .iter()
            .copied()
            .chain([
                "GIT_CONFIG_KEY_0",
                "GIT_CONFIG_VALUE_7",
                "GIT_TRACE",
                "GIT_TRACE_PERFORMANCE",
                "GIT_TRACE2_EVENT",
            ])
            .collect();
        let kept = [
            "GIT_CONFIG_GLOBAL",
            "GIT_CONFIG_NOSYSTEM",
            "GIT_CEILING_DIRECTORIES",
            "GIT_NO_REPLACE_OBJECTS",
            "LC_ALL",
        ];
        for name in removed.iter().chain(kept.iter()) {
            command.env(name, "/srv/x");
        }
        scrub(&mut command);
        for name in removed {
            assert_eq!(value_of(&command, name), Some(None), "{name}");
        }
        for name in kept {
            assert_eq!(
                value_of(&command, name),
                Some(Some(OsString::from("/srv/x"))),
                "{name}"
            );
        }
    }

    #[test]
    fn a_failure_is_told_by_its_status_and_the_first_line_of_what_git_said() {
        let ran = Ran {
            code: 3,
            stdout: Vec::new(),
            stderr: "fatal: first\nsecond\n".to_owned(),
        };
        match ran.success(RepositoryStep::Open) {
            Err(RepositoryError::Refused { step, reason }) => {
                assert_eq!(step, RepositoryStep::Open);
                assert_eq!(reason, "git exited with status 3: fatal: first");
            }
            other => panic!("expected a refusal, got {:?}", other.map(|ran| ran.code)),
        }
    }
}
