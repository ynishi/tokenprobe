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
//!     Ledger::work_statements ─> the last statement of the work it names
//!       ─> WorkStatusOutput
//! say ID done|dropped  (ADR-111)
//!   WorkId                                  found valid before the ledger is opened
//!   the directory opened to read, then to write
//!     Ledger::work_say(work, says, made_in) ─> KeepOutcome ─> WorkSayOutput
//! export [--definition FILE | --template NAME] [--repository DIR]
//!        [--github OWNER/NAME]  (ADR-111)
//!   the definition read before the ledger is opened, one of unit run refused
//!     (WorkExportUnderRunUnit, nothing written); the ledger opened to read
//!   Ledger::work_statements                          read once
//!   with a definition:    Ledger::outcomes(all)      the judge reads the work
//!                           facts once, before the commits are judged (ADR-114)
//!                           ─> ReadOutcomes::work_facts, ReadOutcomes::work
//!                           ─> WorkOutcomes (each commit's makers, place,
//!                              whether it counts, state; each work's part;
//!                              the commits placed with no link among them)
//!   without one:          Ledger::links(all, records only)
//!                           ─> Ledger::work_facts_naming(the links' commits)
//!                           ─> CommitPlaces::of (each linked commit placed,
//!                              and each commit placed with no link)
//! place --writer NAME [--batch ID] [--repository DIR]
//!       (--session ID (--prompt ID | --call ID) | --commit HASH) ... | --stdin
//!   a commit: only its form here; the repository (the current directory by
//!   default) is asked of it when it is received (ADR-114)
//!   WorkPlaces::of(the calls)   the pieces of work a call is placed in
//!   ─> WorksHeader, WorkLine a work, CommitLine a commit, WorksEnd ─> out
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: whether a mark is accepted, which mark it follows and
//!   what a scope has open are the core's. Only the form of the words is
//!   checked here, and the scope is chosen from the options.
//! - A mark or a statement the ledger does not accept is an error with exit
//!   code 2 and writes nothing; one it accepts, or finds already kept, is exit
//!   code 0.
//! - The session a command runs in is read from the environment and kept with
//!   the mark as data; it places nothing.
//!
//! # Errors
//!
//! `WorkId`, `WorkLabel` and `Session` for the words given, `NoSession` and
//! `NoWorkingDir` for a scope that cannot be named, `Work` for what the ledger
//! did not accept or could not do before it wrote the mark, `WorkRecorded` for a
//! mark that was written and could not be read back, `WorkSay` and `WorkSaid`
//! for a statement, as `Work` and `WorkRecorded` are for a mark, and
//! `WorkMarks`, `WorkDeclarations` and `WorkStatements` for marks, declarations
//! or statements that cannot be listed, `WorkExportUnderRunUnit` for
//! `export` given a definition of unit `run`: see [`super::error`].

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use tokenprobe::app::ports::Scope;
use tokenprobe::app::ports::hook::WorkingDir;
use tokenprobe::app::ports::outcome::PullRequestEvidence;
use tokenprobe::app::work::{PlaceAsked, ScopeAsked, WorkFacts};
use tokenprobe::domain::call::Calls;
use tokenprobe::domain::commit::{CommitHash, ObjectHash, ObjectHashError};
use tokenprobe::domain::ids::{BatchId, IdError, SessionId, WriterName};
use tokenprobe::domain::link::links::EvidencePolicy;
use tokenprobe::domain::outcome::Unit;
use tokenprobe::domain::place::CommitWork;
use tokenprobe::domain::placement::{
    Basis, DeclaredWork, LineResult, PlacementAsked, PlacementSays, SubjectAsked, Written,
};
use tokenprobe::domain::price::Pricing;
use tokenprobe::domain::prompt::PromptRef;
use tokenprobe::domain::uncounted::DamagedFile;
use tokenprobe::domain::work::{
    WorkAsked, WorkGroup, WorkId, WorkLabel, WorkPlaces, WorkStated, WorkStatements,
};
use tokenprobe::domain::work_outcome::{CommitPlaces, JudgedCommit, PlacedCommit, WorkOutcomes};
use tokenprobe::infra::git::GitEvidence;
use tokenprobe::infra::github::{GhCli, GitHubEvidence, GitHubRepository};
use tokenprobe::infra::ledger::Ledger;
use tokenprobe::infra::wire_names;

use super::args::{Args, BasisArg, PlaceArgs, ScopeArgs, StatedArg, WorkAction};
use super::export::{damaged_notice, place_damaged_notice, write_line};
use super::files::{self, DefinitionAsked, Wanted};
use super::location::{Environment, Location, Source};
use super::output::{
    CommitFacts, CommitLine, CommitOf, CommitsByPlace, DecidedCounts, TieCounts, WorkDeclareOutput,
    WorkFacts as OutputWorkFacts, WorkLine, WorkOutput, WorkPlaceOutput, WorkSayOutput,
    WorkStatusOutput, WorksDefinition, WorksEnd, WorksHeader, place_lines_text,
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
    /// Keep this statement of this work.
    Say(WorkId, WorkStated),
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
    /// Write the document `tokenprobe.works`. The definition is read by
    /// [`export`], before the ledger is opened.
    Export {
        /// `--definition`.
        definition: Option<PathBuf>,
        /// `--template`.
        template: Option<String>,
        /// `--repository`.
        repository: Option<PathBuf>,
        /// `--github`.
        github: Option<String>,
    },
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

/// What `work export` was asked.
pub(super) struct ExportAsked<'a> {
    pub(super) definition: Option<&'a Path>,
    pub(super) template: Option<&'a str>,
    pub(super) repository: Option<&'a Path>,
    pub(super) github: Option<&'a str>,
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

/// Keeps the statement that `work` is `says` in `ledger` and writes what came
/// of it: a statement the ledger does not accept is an error, as a mark is.
pub(super) fn say(
    json: bool,
    ledger: &Ledger,
    location: Location,
    work: WorkId,
    says: WorkStated,
    environment: &Environment,
) -> Result<Finished, CliError> {
    let kept = ledger
        .work_say(work, says, session_of(environment))
        .map_err(|source| {
            if source.was_written() {
                CliError::WorkSaid(source)
            } else {
                CliError::WorkSay(source)
            }
        })?;
    let output = WorkSayOutput::new(location, &kept);
    render(json, &output, WorkSayOutput::text).map(Finished::done)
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
    let repository = GitEvidence::new(&repository);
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
    let repository = GitEvidence::new(repository);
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
        WorkAction::Say { id, says } => Ok(Asked::Say(
            work(id)?,
            match says {
                StatedArg::Done => WorkStated::Done,
                StatedArg::Dropped => WorkStated::Dropped,
            },
        )),
        WorkAction::Export {
            definition,
            template,
            repository,
            github,
        } => Ok(Asked::Export {
            definition: definition.clone(),
            template: template.clone(),
            repository: repository.clone(),
            github: github.clone(),
        }),
    }
}

/// Writes the document `tokenprobe.works` of `ledger` to `out`: a header, one
/// line a piece of work, one line a linked commit, and an end line (ADR-111).
///
/// The definition, when one is asked, is read and checked before the ledger
/// is opened; one of unit `run` is refused (`WorkExportUnderRunUnit`), since
/// the part of a piece of work is defined only under the unit `work`. With
/// one, the commits are judged as `outcomes` judges them,
/// over the whole ledger; without one, the links are read under records only
/// (ADR-11) and nothing is judged. Either way each commit is placed by the
/// one entrance of the core from a link to a place,
/// [`PlacedCommit::of`](tokenprobe::domain::work_outcome::PlacedCommit::of)
/// (through [`WorkOutcomes`] with a definition, [`CommitPlaces::of`]
/// without one), and nothing is decided here.
pub(super) fn export(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    out: &mut dyn Write,
    asked: &ExportAsked<'_>,
) -> Result<Finished, CliError> {
    let definition = match (asked.definition, asked.template) {
        (None, None) => None,
        (file, template) => {
            files::read(&Wanted {
                definition: Some(DefinitionAsked { file, template }),
                ..Wanted::default()
            })?
            .definition
        }
    };
    // The part of a piece of work is defined only under the unit `work`
    // (ADR-111): a definition of unit `run` is refused before the ledger is
    // opened, and nothing is written.
    if definition
        .as_ref()
        .is_some_and(|definition| definition.unit() == Unit::Run)
    {
        return Err(CliError::WorkExportUnderRunUnit);
    }
    let github = asked
        .github
        .map(GitHubRepository::try_from)
        .transpose()
        .map_err(CliError::GitHubRepository)?;
    let (location, ledger) = open_existing(args, environment, platform)?;
    let (statements, damaged_statements) =
        ledger.work_statements().map_err(CliError::WorkStatements)?;
    let statement_damaged: Vec<&DamagedFile> = damaged_statements.files().iter().collect();
    let pricing = Pricing::NoTable;
    match definition {
        Some(definition) => {
            let repository = GitEvidence::new(asked.repository.unwrap_or(Path::new(".")));
            let hosting = github.map(|name| GitHubEvidence::new(GhCli::new(), name));
            let pull_requests = hosting
                .as_ref()
                .map(|reader| reader as &dyn PullRequestEvidence);
            // The judge reads what the ledger holds about work once, before
            // the commits are judged, its placement files named by the commits
            // of the sightings and the corrections (ADR-114); nothing is read
            // again here.
            let read = ledger
                .outcomes(
                    &Scope::All,
                    &definition,
                    &pricing,
                    &repository,
                    pull_requests,
                )
                .map_err(CliError::Outcomes)?;
            // A definition of unit `run` was refused above, so the judge read
            // the facts of work and what came of each piece of work.
            let Some(facts) = read.work_facts() else {
                return Err(CliError::WorkExportUnjudged);
            };
            let Some(outcomes) = read.work(&pricing)? else {
                return Err(CliError::WorkExportUnjudged);
            };
            let commits: Vec<CommitFacts<'_, '_>> = outcomes.commits().map(judged_facts).collect();
            Document {
                from: location.from,
                facts,
                statements: &statements,
                statement_damaged: &statement_damaged,
            }
            .write(
                out,
                Some(WorksDefinition::of(read.account())),
                read.account().range_calls(),
                &commits,
                Some(&outcomes),
                read.damaged().files(),
            )
        }
        None => {
            let read = ledger
                .links(&Scope::All, EvidencePolicy::RecordsOnly, &pricing)
                .map_err(CliError::Links)?;
            // The placement files named by the commits the links were read
            // from, as where commits are judged (ADR-114).
            let facts = ledger
                .work_facts_naming(read.known_commits())
                .map_err(CliError::WorkFacts)?;
            let account = read.account();
            // Each commit the links settle as linked, placed by the one
            // entrance of the core from a link to a place, and each commit
            // placed with no link; written as it is.
            let placed = CommitPlaces::of(account, facts.placed());
            let commits: Vec<CommitFacts<'_, '_>> = placed.iter().map(placed_facts).collect();
            Document {
                from: location.from,
                facts: &facts,
                statements: &statements,
                statement_damaged: &statement_damaged,
            }
            .write(
                out,
                None,
                account.range_calls(),
                &commits,
                None,
                read.damaged().files(),
            )
        }
    }
}

/// The facts of the line of a judged commit.
fn judged_facts<'c, 'a>(judged: &'c JudgedCommit<'a>) -> CommitFacts<'c, 'a> {
    match judged {
        JudgedCommit::Linked {
            unit,
            link,
            makers,
            place,
        } => CommitFacts {
            commit: unit.commit(),
            of: CommitOf::Linked {
                link: *link,
                makers,
                place,
            },
            judged: Some((judged.counted(), unit.verdict().state())),
        },
        JudgedCommit::Placed { commit, place } => CommitFacts {
            commit: commit.commit(),
            of: CommitOf::Placed { place },
            judged: Some((judged.counted(), commit.verdict().state())),
        },
    }
}

/// The facts of the line of a commit placed with no definition.
fn placed_facts<'c, 'a>(placed: &'c PlacedCommit<'a>) -> CommitFacts<'c, 'a> {
    match placed {
        PlacedCommit::Linked {
            commit,
            link,
            makers,
            place,
        } => CommitFacts {
            commit,
            of: CommitOf::Linked {
                link: *link,
                makers,
                place,
            },
            judged: None,
        },
        PlacedCommit::Placed { commit, place } => CommitFacts {
            commit,
            of: CommitOf::Placed { place },
            judged: None,
        },
    }
}

/// What every line of `tokenprobe.works` is read from, whatever the
/// definition.
struct Document<'d> {
    from: Source,
    facts: &'d WorkFacts,
    statements: &'d WorkStatements,
    /// The statement files that could not be read.
    statement_damaged: &'d [&'d DamagedFile],
}

impl Document<'_> {
    /// Writes the header, a line for each piece of work, a line for each
    /// commit of `commits` and the end line to `out`, and flushes it. The
    /// pieces of work are those a start or a declaration made known, those
    /// a call of `calls` is placed in and those a commit is placed in, each
    /// once, in the order of the ids.
    fn write(
        &self,
        out: &mut dyn Write,
        definition: Option<WorksDefinition>,
        calls: &Calls,
        commits: &[CommitFacts<'_, '_>],
        outcomes: Option<&WorkOutcomes<'_>>,
        damaged: &[DamagedFile],
    ) -> Result<Finished, CliError> {
        let marks = self.facts.marks();
        let declared = DeclaredWork::of(marks, self.facts.declarations());
        // The files a place is decided from, and the files a piece of work is
        // read from: those first, then the mark, declaration and statement
        // files, as `report --by work` names them (ADR-110). A declaration or
        // a statement decides no place.
        let place_damaged: Vec<&DamagedFile> =
            self.facts.placed().damaged().files().iter().collect();
        let work_damaged: Vec<&DamagedFile> = self
            .facts
            .damaged()
            .chain(self.statement_damaged.iter().copied())
            .collect();
        let places = WorkPlaces::of(calls, self.facts.placed(), &declared, marks);
        let mut ids: BTreeSet<&WorkId> = declared.declared_work();
        ids.extend(places.groups().map(WorkGroup::work));
        let mut by_work: BTreeMap<&WorkId, (TieCounts, DecidedCounts)> = BTreeMap::new();
        let mut by_place = CommitsByPlace::default();
        for commit in commits {
            let work = commit.work();
            by_place.add(work);
            if let CommitWork::In { work, tie } = work {
                ids.insert(work);
                let (ties, by) = by_work.entry(work).or_default();
                ties.add(tie);
                // A commit in a piece of work has a decision: a broken chain
                // of its own puts it in none.
                if let Some(decided) = commit.decided_by() {
                    by.add(decided);
                }
            }
        }
        let open: BTreeSet<&WorkId> = marks.open_now().into_iter().map(|(_, work)| work).collect();
        write_line(out, &WorksHeader::new(self.from, definition))?;
        let works = ids.len();
        for work in ids {
            let (commits, commits_by) = by_work.remove(work).unwrap_or_default();
            write_line(
                out,
                &WorkLine::of(OutputWorkFacts {
                    work,
                    label: declared.label_of(work),
                    open: open.contains(work),
                    marks,
                    statements: self.statements,
                    commits,
                    commits_by,
                    part: outcomes.map(|outcomes| outcomes.part_of(work)),
                }),
            )?;
        }
        for commit in commits {
            write_line(out, &CommitLine::of(commit))?;
        }
        // Counts of lines in memory fit a `u64`; the saturation only keeps
        // the conversion total.
        let count = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
        write_line(
            out,
            &WorksEnd::new(
                count(works),
                count(commits.len()),
                by_place,
                // Null without a definition, and under one that counts
                // estimates (ADR-117).
                outcomes.and_then(WorkOutcomes::passed_over),
                damaged,
                place_damaged.iter().copied(),
                work_damaged.iter().copied(),
            ),
        )?;
        out.flush().map_err(CliError::Write)?;
        let mut finished = Finished::done(String::new());
        finished
            .notices
            .extend(damaged_notice(count(damaged.len())));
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
}

/// The notice of the work mark, declaration and statement files that could not
/// be read, when any could not; none for none.
fn work_damaged_notice(number: u64) -> Option<String> {
    match number {
        0 => None,
        1 => Some(
            "1 work mark, declaration or statement file could not be read: \
             work_damaged_files of the end line names it"
                .to_owned(),
        ),
        number => Some(format!(
            "{number} work mark, declaration or statement files could not be read: \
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
    // The last statement of the work the scope names (ADR-111). A statement
    // file that cannot be read is counted with the damaged files, and breaks
    // the chain of the work it is filed under.
    let (statements, damaged_statements) =
        ledger.work_statements().map_err(CliError::WorkStatements)?;
    let output = WorkStatusOutput::new(
        location,
        &scope,
        &marks,
        &declared,
        &statements,
        damaged
            .files()
            .iter()
            .chain(damaged_declarations.files())
            .chain(damaged_statements.files()),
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
