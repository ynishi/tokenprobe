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
//!     Ledger::work_scope, Ledger::work_marks, Ledger::work_declarations
//!       ─> DeclaredWork (the labels)
//!       ─> WorkStatusOutput
//! declare ID [--label WORD]
//!     Ledger::work_declare(work, label, made_in) ─> KeepOutcome ─> WorkDeclareOutput
//! export  (ADR-143, ADR-145)
//!   the ledger opened to read
//!   Ledger::links(all)
//!     ─> Ledger::work_facts_naming(the links' commits)
//!     ─> CommitPlaces::of        each linked commit placed, and each commit
//!                                placed with no link
//!   the pieces of work: those a start or a declaration made known, those a
//!   call is placed in and those a commit is placed in
//!   ─> WorksHeader, WorkLine a work, CommitLine a commit, WorksEnd ─> out
//! place --writer NAME [--batch ID] [--repository DIR]
//!       (--session ID (--prompt ID | --call ID) | --commit HASH) ... | --stdin
//!   a commit: only its form here; the repository (the current directory by
//!   default) is asked of it when it is received (ADR-114)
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
//! mark that was written and could not be read back, `WorkDeclare` and
//! `WorkDeclared` for a declaration, as `Work` and `WorkRecorded` are for a
//! mark, `WorkMarks` and `WorkDeclarations` for marks or declarations that
//! cannot be listed, and `Links` and `WorkFacts` for what `export` reads: see
//! [`super::error`].

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use tokenprobe::app::ports::Scope;
use tokenprobe::app::ports::hook::WorkingDir;
use tokenprobe::app::work::{PlaceAsked, ScopeAsked};
use tokenprobe::domain::commit::{CommitHash, ObjectHash, ObjectHashError};
use tokenprobe::domain::commit_places::CommitPlaces;
use tokenprobe::domain::ids::{BatchId, IdError, SessionId, WriterName};
use tokenprobe::domain::place::CommitWork;
use tokenprobe::domain::placement::{
    Basis, DeclaredWork, LineResult, PlacementAsked, PlacementSays, SubjectAsked, Written,
};
use tokenprobe::domain::prompt::PromptRef;
use tokenprobe::domain::uncounted::DamagedFile;
use tokenprobe::domain::work::{WorkAsked, WorkId, WorkLabel};
use tokenprobe::infra::git::GitCommits;
use tokenprobe::infra::ledger::Ledger;
use tokenprobe::infra::wire_names;

use super::args::{Args, BasisArg, PlaceArgs, ScopeArgs, WorkAction};
use super::export::{IN_END_LINE, damaged_notice, place_damaged_notice, write_line};
use super::location::{Environment, Location};
use super::output::{
    CommitLine, WorkDeclareOutput, WorkLine, WorkOutput, WorkPlaceOutput, WorkStatusOutput,
    WorksEnd, WorksHeader, place_lines_text,
};
use super::{CliError, EXIT_DISAGREE, EXIT_OK, Finished, Platform, open_existing, render};

/// What a `work` command asks, its words checked by the core's constructors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Asked {
    /// Keep this mark in this scope.
    Mark(WorkAsked, ScopeAsked),
    /// Show this scope.
    Status(ScopeAsked),
    /// Keep this declaration.
    Declare(WorkId, Option<WorkLabel>),
    /// Receive this one placement.
    Place(PlaceRequest),
    /// Receive the placements of standard input, sent by this writer in this
    /// batch.
    PlaceStdin {
        /// The name the writer gives.
        writer: WriterName,
        /// The batch, when one is named.
        batch: Option<BatchId>,
        /// `--repository`, the current directory by default: the repository
        /// a commit is asked of when it is received (ADR-114).
        repository: PathBuf,
    },
    /// Write the document `tokenprobe.works`.
    Export,
}

/// The one placement of `work place`, with the repository a commit is asked
/// of when it is received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlaceRequest {
    /// The placement.
    pub(super) asked: PlaceAsked,
    /// `--repository`, the current directory by default (ADR-114).
    pub(super) repository: PathBuf,
}

/// Why a line of standard input is not a placement.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LineProblem {
    /// It is not the JSON object of a placement.
    #[error("it is not a JSON object of a placement")]
    Json(#[source] serde_json::Error),
    /// A value is not an id.
    #[error("its {0} is not valid")]
    Word(&'static str, #[source] IdError),
    /// It names none of a prompt, a call and a commit, or more than one.
    #[error("it names none of a prompt, a call and a commit, or more than one")]
    Subject,
    /// Its commit is not a full hash.
    #[error("its commit is not a full hash")]
    Commit(#[source] ObjectHashError),
    /// Its `says` is not `{"work":ID}`, `"none"` or `"withdraw"`.
    #[error("its says is not {{\"work\":ID}}, \"none\" or \"withdraw\"")]
    Says,
    /// Its `basis` is not `estimate`, `stated` or `test`.
    #[error("its basis is not estimate, stated or test")]
    Basis,
}

/// A line of standard input, as it is written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LineDto {
    prompt: Option<PromptDto>,
    call: Option<CallDto>,
    /// A commit, by its full hash (ADR-114).
    commit: Option<String>,
    says: SaysDto,
    basis: String,
    method: Option<String>,
    key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PromptDto {
    session: String,
    prompt: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CallDto {
    session: String,
    request: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SaysDto {
    Word(String),
    Work(WorkDto),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkDto {
    work: String,
}

/// The id `text` names, or why it is not one.
fn id_of<'t, T>(text: &'t str) -> Result<T, IdError>
where
    T: TryFrom<&'t str, Error = IdError>,
{
    T::try_from(text)
}

/// The id the option `what` was given, or the error that names the option.
fn option_id<'t, T>(what: &'static str, text: &'t str) -> Result<T, CliError>
where
    T: TryFrom<&'t str, Error = IdError>,
{
    id_of(text).map_err(|source| CliError::PlaceWord { what, source })
}

/// The commit a full hash names. Only its form is checked here: whether the
/// repository has it is asked when the placement is received (ADR-114), and
/// one it does not have is refused there.
fn commit_of(text: &str) -> Result<CommitHash, ObjectHashError> {
    ObjectHash::try_from(text).map(CommitHash::from_object)
}

/// The basis a word of the format names.
fn basis_named(word: &str) -> Option<Basis> {
    Basis::ALL
        .into_iter()
        .find(|basis| wire_names::placement_basis(*basis) == word)
}

/// The placement one line of standard input asks for.
fn line_of(text: &str) -> Result<PlacementAsked, LineProblem> {
    let line: LineDto = serde_json::from_str(text).map_err(LineProblem::Json)?;
    let subject = match (&line.prompt, &line.call, &line.commit) {
        (Some(prompt), None, None) => SubjectAsked::Prompt(PromptRef::new(
            id_of(&prompt.session).map_err(|source| LineProblem::Word("session", source))?,
            id_of(&prompt.prompt).map_err(|source| LineProblem::Word("prompt", source))?,
        )),
        (None, Some(call), None) => SubjectAsked::Call {
            session: id_of(&call.session).map_err(|source| LineProblem::Word("session", source))?,
            request: id_of(&call.request).map_err(|source| LineProblem::Word("request", source))?,
        },
        (None, None, Some(commit)) => {
            SubjectAsked::Commit(commit_of(commit).map_err(LineProblem::Commit)?)
        }
        _ => return Err(LineProblem::Subject),
    };
    let says = match &line.says {
        SaysDto::Work(work) => PlacementSays::Work(
            id_of(&work.work).map_err(|source| LineProblem::Word("work", source))?,
        ),
        SaysDto::Word(said) if said == wire_names::placement_says(&PlacementSays::NoWork) => {
            PlacementSays::NoWork
        }
        SaysDto::Word(said) if said == wire_names::placement_says(&PlacementSays::Withdraw) => {
            PlacementSays::Withdraw
        }
        SaysDto::Word(_) => return Err(LineProblem::Says),
    };
    Ok(PlacementAsked {
        subject,
        says,
        basis: basis_named(&line.basis).ok_or(LineProblem::Basis)?,
        method: line
            .method
            .as_deref()
            .map(id_of)
            .transpose()
            .map_err(|source| LineProblem::Word("method", source))?,
        key: line
            .key
            .as_deref()
            .map(id_of)
            .transpose()
            .map_err(|source| LineProblem::Word("key", source))?,
    })
}

/// The placements of standard input, every line checked before the ledger is
/// opened: a line that is not a placement stops the command, and nothing is
/// written.
pub(super) fn read_lines(input: &mut dyn Read) -> Result<Vec<PlacementAsked>, CliError> {
    let mut text = String::new();
    input
        .read_to_string(&mut text)
        .map_err(CliError::PlaceInput)?;
    text.lines()
        .enumerate()
        .map(|(number, line)| {
            line_of(line).map_err(|source| CliError::PlaceLine {
                line: number.saturating_add(1),
                source,
            })
        })
        .collect()
}

/// What the options of `work place` ask, every word checked.
fn place_of(place: &PlaceArgs, environment: &Environment) -> Result<Asked, CliError> {
    let writer: WriterName = option_id("--writer", &place.writer)?;
    let batch: Option<BatchId> = place
        .batch
        .as_deref()
        .map(|text| option_id("--batch", text))
        .transpose()?;
    let repository = place
        .repository
        .clone()
        .unwrap_or_else(|| PathBuf::from("."));
    if place.stdin {
        return Ok(Asked::PlaceStdin {
            writer,
            batch,
            repository,
        });
    }
    let session = || -> Result<SessionId, CliError> {
        option_id(
            "--session",
            place
                .session
                .as_deref()
                .ok_or(CliError::PlaceNeeds("--session"))?,
        )
    };
    let subject = match (&place.prompt, &place.call, &place.commit) {
        (Some(prompt), None, None) => {
            SubjectAsked::Prompt(PromptRef::new(session()?, option_id("--prompt", prompt)?))
        }
        (None, Some(call), None) => SubjectAsked::Call {
            session: session()?,
            request: option_id("--call", call)?,
        },
        // A commit is of no session (ADR-114).
        (None, None, Some(commit)) => {
            SubjectAsked::Commit(commit_of(commit).map_err(CliError::Commit)?)
        }
        _ => return Err(CliError::PlaceNeeds("one of --prompt, --call and --commit")),
    };
    let says = match (&place.work, place.none, place.withdraw) {
        (Some(work), false, false) => PlacementSays::Work(option_id("--work", work)?),
        (None, true, false) => PlacementSays::NoWork,
        (None, false, true) => PlacementSays::Withdraw,
        _ => return Err(CliError::PlaceNeeds("one of --work, --none and --withdraw")),
    };
    let basis = match place.basis.ok_or(CliError::PlaceNeeds("--basis"))? {
        BasisArg::Estimate => Basis::Estimate,
        BasisArg::Stated => Basis::Stated,
        BasisArg::Test => Basis::Test,
    };
    let line = PlacementAsked {
        subject,
        says,
        basis,
        method: place
            .method
            .as_deref()
            .map(|text| option_id("--method", text))
            .transpose()?,
        key: place
            .key
            .as_deref()
            .map(|text| option_id("--key", text))
            .transpose()?,
    };
    Ok(Asked::Place(PlaceRequest {
        repository,
        asked: PlaceAsked {
            lines: vec![line],
            writer,
            batch,
            made_in: session_of(environment),
        },
    }))
}

/// Keeps the declaration of `work` in `ledger` and writes what came of it.
pub(super) fn declare(
    json: bool,
    ledger: &Ledger,
    location: Location,
    work: WorkId,
    label: Option<WorkLabel>,
    environment: &Environment,
) -> Result<Finished, CliError> {
    let kept = ledger
        .work_declare(work, label, session_of(environment))
        .map_err(|source| {
            if source.was_written() {
                CliError::WorkDeclared(source)
            } else {
                CliError::WorkDeclare(source)
            }
        })?;
    let output = WorkDeclareOutput::new(location, &kept);
    render(json, &output, WorkDeclareOutput::text).map(Finished::done)
}

/// Receives the one placement of `asked` in `ledger` and writes what came of
/// it: a placement the ledger does not accept is an error, as a mark is.
pub(super) fn place(
    json: bool,
    ledger: &Ledger,
    location: Location,
    request: PlaceRequest,
) -> Result<Finished, CliError> {
    let PlaceRequest { asked, repository } = request;
    // Asked only when a line names a commit (ADR-114).
    let repository = GitCommits::new(&repository);
    let mut outcome = ledger
        .work_place(asked.clone(), &repository)
        .map_err(CliError::WorkPlace)?;
    if let Some(stop) = outcome.stopped_by.take() {
        return Err(CliError::PlaceStopped(stop));
    }
    let result = outcome.lines.into_iter().next();
    match result {
        Some(LineResult::Refused(refused)) => Err(CliError::Placement(refused)),
        Some(result) => {
            let output = WorkPlaceOutput::new(location, &asked, &result);
            render(json, &output, WorkPlaceOutput::text).map(Finished::done)
        }
        None => Err(CliError::PlaceNeeds("a placement")),
    }
}

/// Receives the placements of standard input in `ledger` and writes, a JSON
/// line each, what every line came to. The code is 0 only when every line was
/// kept or already kept; what stopped the writing, if anything did, is a
/// notice.
pub(super) fn place_lines(
    ledger: &Ledger,
    asked: PlaceAsked,
    repository: &Path,
) -> Result<Finished, CliError> {
    // Asked only when a line names a commit (ADR-114).
    let repository = GitCommits::new(repository);
    let outcome = ledger
        .work_place(asked.clone(), &repository)
        .map_err(CliError::WorkPlace)?;
    let text = place_lines_text(&asked, &outcome).map_err(CliError::Json)?;
    Ok(Finished {
        text,
        notices: outcome
            .stopped_by
            .iter()
            .map(|stop| super::error::chain(stop))
            .collect(),
        code: if outcome.written == Written::All {
            EXIT_OK
        } else {
            EXIT_DISAGREE
        },
    })
}

/// The session the agent's environment names, when it names one that is an id.
pub(super) fn session_of(environment: &Environment) -> Option<SessionId> {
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
        WorkAction::Declare { id, label } => Ok(Asked::Declare(
            work(id)?,
            label
                .as_deref()
                .map(|word| WorkLabel::try_from(word).map_err(CliError::WorkLabel))
                .transpose()?,
        )),
        WorkAction::Place(place) => place_of(place, environment),
        WorkAction::Export => Ok(Asked::Export),
    }
}

/// Writes the document `tokenprobe.works` of the ledger to `out`: a header, one
/// line a piece of work, one line a linked commit or a commit placed with no
/// link, and an end line that counts the lines (ADR-143, ADR-145).
///
/// Each commit is placed by the one entrance of the core from a link to a
/// place, [`CommitPlaces::of`], and nothing is decided here. The pieces of work
/// are those a start or a declaration made known, those a call is placed in and
/// those a commit is placed in, each once, in the order of the ids.
pub(super) fn export(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    out: &mut dyn Write,
) -> Result<Finished, CliError> {
    let (location, ledger) = open_existing(args, environment, platform)?;
    let read = ledger.links(&Scope::All).map_err(CliError::Links)?;
    // The placement files named by the commits the links were read from
    // (ADR-114).
    let facts = ledger
        .work_facts_naming(read.known_commits())
        .map_err(CliError::WorkFacts)?;
    let account = read.account();
    let commits = CommitPlaces::of(account, facts.placed());
    let marks = facts.marks();
    let declared = DeclaredWork::of(marks, facts.declarations());
    let mut works: BTreeSet<&WorkId> = declared.declared_work();
    works.extend(facts.placed().works_of(account.range_calls()));
    for commit in commits.iter() {
        if let CommitWork::In { work, .. } = commit.work() {
            works.insert(work);
        }
    }
    let open: BTreeSet<&WorkId> = marks.open_now().into_iter().map(|(_, work)| work).collect();

    write_line(out, &WorksHeader::new(location.from))?;
    for work in &works {
        write_line(
            out,
            &WorkLine::of(work, declared.label_of(work), open.contains(work), marks),
        )?;
    }
    let mut commit_lines: usize = 0;
    for commit in commits.iter() {
        write_line(out, &CommitLine::of(commit))?;
        commit_lines = commit_lines.saturating_add(1);
    }
    // Counts of lines in memory fit a `u64`; the saturation only keeps the
    // conversion total.
    let count = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    let damaged = read.damaged().files();
    let place_damaged = facts.placed().damaged().files();
    // The files a piece of work is read from: those a place is decided from
    // first, then the mark and declaration files (ADR-110).
    let work_damaged: Vec<&DamagedFile> = facts.damaged().collect();
    write_line(
        out,
        &WorksEnd::new(
            count(works.len()),
            count(commit_lines),
            damaged,
            place_damaged,
            work_damaged.iter().copied(),
        ),
    )?;
    out.flush().map_err(CliError::Write)?;
    let mut finished = Finished::done(String::new());
    finished
        .notices
        .extend(damaged_notice(count(damaged.len()), IN_END_LINE));
    finished
        .notices
        .extend(place_damaged_notice(count(place_damaged.len())));
    // The files of `work_damaged_files` that are not among those of
    // `place_damaged_files`, told once each.
    finished.notices.extend(work_damaged_notice(count(
        work_damaged.len().saturating_sub(place_damaged.len()),
    )));
    Ok(finished)
}

/// The notice of the work mark and declaration files that could not be read,
/// when any could not; none for none.
fn work_damaged_notice(number: u64) -> Option<String> {
    match number {
        0 => None,
        1 => Some(
            "1 work mark or declaration file could not be read: \
             work_damaged_files of the end line names it"
                .to_owned(),
        ),
        number => Some(format!(
            "{number} work mark or declaration files could not be read: \
             work_damaged_files of the end line names them"
        )),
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
    // The label of a piece of work is its start's or its declaration's
    // (ADR-110). A declaration file that cannot be read is a work not
    // declared, and is counted with the damaged mark files (ADR-85).
    let (declarations, damaged_declarations) = ledger
        .work_declarations()
        .map_err(CliError::WorkDeclarations)?;
    let declared = DeclaredWork::of(&marks, &declarations);
    let output = WorkStatusOutput::new(
        location,
        &scope,
        &marks,
        &declared,
        damaged.files().iter().chain(damaged_declarations.files()),
    );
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

    #[test]
    fn a_line_names_a_commit_by_its_full_hash_and_one_subject_only() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let line = line_of(&format!(
            r#"{{"commit":"{hash}","says":{{"work":"w"}},"basis":"stated"}}"#
        ))
        .expect("a placement");
        assert!(
            matches!(&line.subject, SubjectAsked::Commit(commit) if commit.as_str() == hash),
            "{line:?}"
        );
        // Only its form is checked here: the repository is asked when the
        // placement is received (ADR-114).
        assert!(matches!(
            line_of(r#"{"commit":"0123abc","says":"none","basis":"stated"}"#),
            Err(LineProblem::Commit(ObjectHashError::WrongLength))
        ));
        assert!(matches!(
            line_of(&format!(
                r#"{{"commit":"{hash}","call":{{"session":"s","request":"r"}},"says":"none","basis":"stated"}}"#
            )),
            Err(LineProblem::Subject)
        ));
    }
}
