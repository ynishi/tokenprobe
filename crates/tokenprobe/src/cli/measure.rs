//! `measure`: judges first whether the figures of a range can be trusted, and
//! only then reports the yield as a set (REQ-28, REQ-29, REQ-31, REQ-32;
//! ADR-25, ADR-26, ADR-30).
//!
//! ```text
//! --definition FILE | --template NAME ─> Definition         (read before the ledger,
//!                                                            by `files::read`)
//! --github OWNER/NAME ─> GitHubEvidence(GhCli)  | none: nothing is sent
//! --repository DIR (default: the current directory) ─> GitEvidence
//! Ledger::measure(scope, definition, git, github) ─> ReadMeasure { report, damaged }
//!                                                 ─> MeasureOutput ─> text | JSON
//! Measured::Run:  Offered::Measure      ─> exit 0
//!                 Offered::Withheld     ─> exit 1 (the answer is no: the figures
//!                                                  cannot be trusted)
//! Measured::Work: WorkOffered::Measure  ─> exit 0
//!                 WorkOffered::Withheld ─> exit 1
//! --session under a definition of unit `work`: refused by the core before it
//!   reads the ledger (ReadOutcomesError::SessionUnderWorkUnit) ─> exit 2
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: whether the figures can be trusted, and every value of
//!   the set, are the core's ([`tokenprobe::domain::measure::MeasureReport`]
//!   under the unit `run`, [`tokenprobe::domain::measure::WorkMeasureReport`]
//!   under the unit `work`), and so is the refusal of one session under the
//!   unit `work`. The code follows what the core offered.
//! - What the user wrote (the definition, the name given to `--github`) is read
//!   and checked before the ledger is opened, as for `outcomes`.

use std::path::Path;

use tokenprobe::app::measure::Measured;
use tokenprobe::app::ports::outcome::PullRequestEvidence;
use tokenprobe::domain::measure::{Offered, WorkOffered};
use tokenprobe::infra::git::GitEvidence;
use tokenprobe::infra::github::{GhCli, GitHubEvidence, GitHubRepository};

use super::args::Args;
use super::files::{self, DefinitionAsked, Wanted};
use super::output::MeasureOutput;
use super::{
    CliError, EXIT_DISAGREE, EXIT_OK, Environment, Finished, Platform, open_existing,
    parse_session, render, scope,
};

/// What `measure` was asked.
pub(super) struct Asked<'a> {
    pub(super) definition: Option<&'a Path>,
    pub(super) template: Option<&'a str>,
    pub(super) session: Option<&'a str>,
    pub(super) repository: Option<&'a Path>,
    pub(super) github: Option<&'a str>,
}

/// Runs `measure`.
pub(super) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    asked: &Asked<'_>,
) -> Result<Finished, CliError> {
    let session = parse_session(asked.session)?;
    let given = files::read(&Wanted {
        definition: Some(DefinitionAsked {
            file: asked.definition,
            template: asked.template,
        }),
        ..Wanted::default()
    })?;
    let definition = given.definition.ok_or(CliError::DefinitionChoice)?;
    let github = asked
        .github
        .map(GitHubRepository::try_from)
        .transpose()
        .map_err(CliError::GitHubRepository)?;
    let (location, ledger) = open_existing(args, environment, platform)?;
    let repository = GitEvidence::new(asked.repository.unwrap_or(Path::new(".")));
    let hosting = github.map(|name| GitHubEvidence::new(GhCli::new(), name));
    let pull_requests = hosting
        .as_ref()
        .map(|reader| reader as &dyn PullRequestEvidence);
    let read = ledger
        .measure(
            &scope(session.as_ref()),
            &definition,
            &repository,
            pull_requests,
        )
        .map_err(CliError::Measure)?;
    let code = match read.report() {
        Measured::Run(report) => match report.offered() {
            Offered::Measure(_) => EXIT_OK,
            Offered::Withheld(_) => EXIT_DISAGREE,
        },
        Measured::Work(report) => match report.offered() {
            WorkOffered::Measure(_) => EXIT_OK,
            WorkOffered::Withheld(_) => EXIT_DISAGREE,
        },
    };
    let output = MeasureOutput::new(location, session.as_ref(), &read, asked.github);
    let text = render(args.json, &output, MeasureOutput::text)?;
    Ok(Finished {
        text,
        notices: Vec::new(),
        code,
    })
}
