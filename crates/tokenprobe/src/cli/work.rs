//! `work`: names a piece of work, so that the calls made for it are bundled into
//! one (REQ-40; ADR-106).
//!
//! ```text
//! start ID [--label WORD] | continue [ID] | stop | status
//!     [--session [ID] | --worktree]
//!   WorkId, WorkLabel, SessionId           found valid before the ledger is opened
//!   the scope: --session ID                 that session
//!              --session                    the session CLAUDE_CODE_SESSION_ID names
//!              --worktree, or neither       the worktree of the working directory
//!   start, continue, stop: the directory opened to read (a directory that is not
//!     a ledger is refused and nothing is made in it), then to write
//!     Ledger::work_mark(asked, scope, made_in) ─> Marked ─> WorkOutput
//!   status: the ledger opened to read
//!     Ledger::work_scope, Ledger::work_marks ─> WorkStatusOutput
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: whether a mark is accepted, which mark it follows and
//!   what a scope has open are the core's. Only the form of the words is
//!   checked here, and the scope is chosen from the options.
//! - A mark the ledger does not accept is an error with exit code 2 and writes
//!   nothing; one it accepts, or finds already kept, is exit code 0.
//! - The session a command runs in is read from the environment and kept with
//!   the mark as data; it places nothing.
//!
//! # Errors
//!
//! `WorkId`, `WorkLabel` and `Session` for the words given, `NoSession` and
//! `NoWorkingDir` for a scope that cannot be named, `Work` for what the ledger
//! did not accept or could not do before it wrote the mark, `WorkRecorded` for a
//! mark that was written and could not be read back, and `WorkMarks` for marks
//! that cannot be read: see [`super::error`].

use tokenprobe::app::ports::hook::WorkingDir;
use tokenprobe::app::work::ScopeAsked;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::work::{WorkAsked, WorkId, WorkLabel};
use tokenprobe::infra::ledger::Ledger;

use super::args::{ScopeArgs, WorkAction};
use super::location::{Environment, Location};
use super::output::{WorkOutput, WorkStatusOutput};
use super::{CliError, Finished, render};

/// What a `work` command asks, its words checked by the core's constructors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Asked {
    /// Keep this mark in this scope.
    Mark(WorkAsked, ScopeAsked),
    /// Show this scope.
    Status(ScopeAsked),
}

/// The session the agent's environment names, when it names one that is an id.
fn session_of(environment: &Environment) -> Option<SessionId> {
    environment
        .session_id
        .as_deref()
        .and_then(|value| value.to_str())
        .filter(|text| !text.is_empty())
        .and_then(|text| SessionId::try_from(text).ok())
}

/// The scope the options name.
fn scope_of(scope: &ScopeArgs, environment: &Environment) -> Result<ScopeAsked, CliError> {
    match scope.session.as_deref() {
        Some("") => session_of(environment)
            .map(ScopeAsked::Session)
            .ok_or(CliError::NoSession),
        Some(id) => SessionId::try_from(id)
            .map(ScopeAsked::Session)
            .map_err(CliError::Session),
        None => environment
            .working_dir
            .clone()
            .map(|dir| ScopeAsked::WorktreeOf(WorkingDir::new(dir)))
            .ok_or(CliError::NoWorkingDir),
    }
}

/// What `action` asks, every word checked.
pub(super) fn asked_of(action: &WorkAction, environment: &Environment) -> Result<Asked, CliError> {
    let work = |id: &str| WorkId::try_from(id).map_err(CliError::WorkId);
    match action {
        WorkAction::Start { id, label, scope } => {
            let label = label
                .as_deref()
                .map(|word| WorkLabel::try_from(word).map_err(CliError::WorkLabel))
                .transpose()?;
            Ok(Asked::Mark(
                WorkAsked::Start {
                    work: work(id)?,
                    label,
                },
                scope_of(scope, environment)?,
            ))
        }
        WorkAction::Continue { id, scope } => Ok(Asked::Mark(
            WorkAsked::Continue(id.as_deref().map(work).transpose()?),
            scope_of(scope, environment)?,
        )),
        WorkAction::Stop { scope } => {
            Ok(Asked::Mark(WorkAsked::Stop, scope_of(scope, environment)?))
        }
        WorkAction::Status { scope } => Ok(Asked::Status(scope_of(scope, environment)?)),
    }
}

/// Keeps the mark `asked` makes in `scope` in `ledger` and writes what came of
/// it.
pub(super) fn mark(
    json: bool,
    ledger: &Ledger,
    location: Location,
    asked: WorkAsked,
    scope: ScopeAsked,
    environment: &Environment,
) -> Result<Finished, CliError> {
    let marked = ledger
        .work_mark(asked, scope, session_of(environment))
        .map_err(|source| {
            // A mark that was written is not told as one that was not.
            if source.was_written() {
                CliError::WorkRecorded(source)
            } else {
                CliError::Work(source)
            }
        })?;
    let output = WorkOutput::new(location, &marked);
    render(json, &output, WorkOutput::text).map(Finished::done)
}

/// Writes what the work marks of `ledger` say of `scope`.
pub(super) fn status(
    json: bool,
    ledger: &Ledger,
    location: Location,
    scope: ScopeAsked,
) -> Result<Finished, CliError> {
    let scope = ledger.work_scope(scope).map_err(CliError::Work)?;
    let (marks, damaged) = ledger.work_marks().map_err(CliError::WorkMarks)?;
    let output = WorkStatusOutput::new(location, &scope, &marks, &damaged);
    render(json, &output, WorkStatusOutput::text).map(Finished::done)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::*;

    fn scope(session: Option<&str>) -> ScopeArgs {
        ScopeArgs {
            session: session.map(str::to_owned),
            worktree: false,
        }
    }

    fn environment() -> Environment {
        Environment {
            session_id: Some(OsString::from("s-env")),
            working_dir: Some(PathBuf::from("/srv/tokenprobe-test/repo")),
            ..Environment::default()
        }
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid")
    }

    #[test]
    fn the_scope_is_the_session_given_the_one_of_the_environment_or_the_worktree() {
        let environment = environment();
        assert_eq!(
            scope_of(&scope(Some("s1")), &environment).expect("named"),
            ScopeAsked::Session(session("s1"))
        );
        assert_eq!(
            scope_of(&scope(Some("")), &environment).expect("named"),
            ScopeAsked::Session(session("s-env"))
        );
        assert_eq!(
            scope_of(&scope(None), &environment).expect("named"),
            ScopeAsked::WorktreeOf(WorkingDir::new(PathBuf::from("/srv/tokenprobe-test/repo")))
        );
    }

    #[test]
    fn a_scope_that_cannot_be_named_is_refused() {
        let nothing = Environment::default();
        assert!(matches!(
            scope_of(&scope(Some("")), &nothing),
            Err(CliError::NoSession)
        ));
        assert!(matches!(
            scope_of(&scope(None), &nothing),
            Err(CliError::NoWorkingDir)
        ));
        assert!(matches!(
            scope_of(&scope(Some("a\nb")), &nothing),
            Err(CliError::Session(_))
        ));
    }

    #[test]
    fn the_words_of_a_command_are_checked_before_anything_is_opened() {
        let environment = environment();
        let start = WorkAction::Start {
            id: "issue-12".to_owned(),
            label: Some("fix".to_owned()),
            scope: scope(None),
        };
        assert!(matches!(
            asked_of(&start, &environment),
            Ok(Asked::Mark(WorkAsked::Start { .. }, _))
        ));
        let empty = WorkAction::Start {
            id: String::new(),
            label: None,
            scope: scope(None),
        };
        assert!(matches!(
            asked_of(&empty, &environment),
            Err(CliError::WorkId(_))
        ));
        let label = WorkAction::Start {
            id: "a".to_owned(),
            label: Some(String::new()),
            scope: scope(None),
        };
        assert!(matches!(
            asked_of(&label, &environment),
            Err(CliError::WorkLabel(_))
        ));
        let again = WorkAction::Continue {
            id: None,
            scope: scope(Some("s1")),
        };
        assert_eq!(
            asked_of(&again, &environment).expect("asked"),
            Asked::Mark(
                WorkAsked::Continue(None),
                ScopeAsked::Session(session("s1"))
            )
        );
        let status = WorkAction::Status { scope: scope(None) };
        assert!(matches!(
            asked_of(&status, &environment),
            Ok(Asked::Status(ScopeAsked::WorktreeOf(_)))
        ));
    }
}
