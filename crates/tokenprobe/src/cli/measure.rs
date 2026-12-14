//! `measure`: judges first whether the figures of a range can be trusted, and
//! only then reports the yield as a set (REQ-28, REQ-29, REQ-31, REQ-32;
//! ADR-25, ADR-26, ADR-30).
//!
//! ```text
//! --definition FILE | --template NAME ─> Definition         (read before the ledger)
//! --github OWNER/NAME ─> GitHubEvidence(GhCli)  | none: nothing is sent
//! --repository DIR (default: the current directory) ─> GitEvidence
//! Ledger::measure(scope, definition, git, github) ─> MeasureReport
//!                                                 ─> MeasureOutput ─> text | JSON
//! Offered::Measure  ─> exit 0
//! Offered::Withheld ─> exit 1 (the answer is no: the figures cannot be trusted)
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: whether the figures can be trusted, and every value of
//!   the set, are the core's ([`tokenprobe::domain::measure::MeasureReport`]).
//!   The code follows what the core offered.
//! - What the user wrote (the definition, the name given to `--github`) is read
//!   and checked before the ledger is opened, as for `outcomes`.

use std::path::Path;

use tokenprobe::app::ports::outcome::PullRequestEvidence;
use tokenprobe::domain::measure::Offered;
use tokenprobe::infra::git::GitEvidence;
use tokenprobe::infra::github::{GhCli, GitHubEvidence, GitHubRepository};

use super::args::Args;
use super::outcomes::definition_of;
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
    let definition = definition_of(asked.definition, asked.template)?;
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
    let report = ledger
        .measure(
            &scope(session.as_ref()),
            &definition,
            &repository,
            pull_requests,
        )
        .map_err(CliError::Measure)?;
    let code = match report.offered() {
        Offered::Measure(_) => EXIT_OK,
        Offered::Withheld(_) => EXIT_DISAGREE,
    };
    let output = MeasureOutput::new(location, session.as_ref(), &report, asked.github);
    let text = render(args.json, &output, MeasureOutput::text)?;
    Ok(Finished {
        text,
        notices: Vec::new(),
        code,
    })
}
