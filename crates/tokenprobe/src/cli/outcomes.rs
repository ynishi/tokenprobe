//! `outcomes`: judges each commit linked to a run under an outcome definition,
//! and splits the calls by the state of their run, and with rules of
//! classification by their kind of work too (REQ-13, REQ-15, REQ-17, REQ-18,
//! REQ-20, REQ-26, REQ-27, REQ-32, REQ-35; ADR-28, ADR-81).
//!
//! ```text
//! --template NAME --print ─> the template's text            (no ledger opened)
//! --definition FILE | --template NAME ─> Definition         (read before the ledger)
//! --prices FILE ─> Pricing                                  (read before the ledger)
//! --github OWNER/NAME ─> GitHubEvidence(GhCli)  | none: nothing is sent
//! --repository DIR (default: the current directory) ─> GitEvidence
//! --classes FILE | --classes-template NAME ─> ClassRules   (read before the ledger)
//! Ledger::outcomes(scope, definition, pricing, git, github) ─> OutcomeAccount
//! Ledger::classes(scope, rules, pricing) ─> ReadClasses                  (with rules)
//!   KindStates::of(account, outcomes, calls, pricing) ─> counts and figures by kind
//!                                                         ─> OutcomesOutput ─> text | JSON
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: the one call of [`Ledger::outcomes`] gives every value
//!   the output writes. Which state a commit gets, which part a run's calls go
//!   to and what the parts add up to are the core's
//!   ([`tokenprobe::domain::outcome::OutcomeAccount`]).
//! - Everything the user wrote (the definition, the table, the name given to
//!   `--github`) is read and checked before the ledger is opened, so a file that
//!   is wrong touches no ledger.
//! - GitHub is asked only when `--github` is given; then through the user's own
//!   `gh` (REQ-35). Evidence that cannot be read is not an error: the commit is
//!   unknown, with the reason, and the exit code is 0.

use std::path::Path;

use tokenprobe::app::ports::outcome::PullRequestEvidence;
use tokenprobe::domain::classify::KindStates;
use tokenprobe::domain::outcome::Definition;
use tokenprobe::infra::definition::{self as definition_file, template};
use tokenprobe::infra::git::GitEvidence;
use tokenprobe::infra::github::{GhCli, GitHubEvidence, GitHubRepository};

use super::args::Args;
use super::classes::{RulesOptions, rules_of};
use super::output::OutcomesOutput;
use super::{
    CliError, Environment, Finished, Platform, open_existing, parse_session, pricing_of,
    read_table, render, scope,
};

/// What `outcomes` was asked.
pub(super) struct Asked<'a> {
    pub(super) definition: Option<&'a Path>,
    pub(super) template: Option<&'a str>,
    pub(super) print: bool,
    pub(super) session: Option<&'a str>,
    pub(super) prices: Option<&'a Path>,
    pub(super) repository: Option<&'a Path>,
    pub(super) github: Option<&'a str>,
    pub(super) classes: Option<&'a Path>,
    pub(super) classes_template: Option<&'a str>,
}

/// The options of `outcomes` that name rules of classification.
const CLASSES_OPTIONS: RulesOptions = RulesOptions {
    file: "--classes",
    template: "--classes-template",
};

/// The definition asked for: the file given to `--definition`, or the template
/// named by `--template`, read by the one reader of definitions. `measure`
/// reads its definition here too.
pub(super) fn definition_of(
    definition: Option<&Path>,
    template: Option<&str>,
) -> Result<Definition, CliError> {
    match (definition, template) {
        (Some(path), None) => Ok(definition_file::read(path)?),
        (None, Some(name)) => {
            let text = template(name).ok_or(CliError::DefinitionChoice)?;
            let label = format!("the template {name}");
            Ok(definition_file::definition_of(
                Path::new(&label),
                text.as_bytes(),
            )?)
        }
        _ => Err(CliError::DefinitionChoice),
    }
}

/// Runs `outcomes`.
pub(super) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    asked: &Asked<'_>,
) -> Result<Finished, CliError> {
    if asked.print {
        let name = asked.template.ok_or(CliError::DefinitionChoice)?;
        let text = template(name).ok_or(CliError::DefinitionChoice)?;
        return Ok(Finished::done(text.to_owned()));
    }
    let session = parse_session(asked.session)?;
    let definition = definition_of(asked.definition, asked.template)?;
    let rules = rules_of(
        asked.classes,
        asked.classes_template,
        &CLASSES_OPTIONS,
        false,
    )?;
    let table = read_table(asked.prices)?;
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
    let range = scope(session.as_ref());
    let pricing = pricing_of(table.as_ref());
    let account = ledger
        .outcomes(&range, &definition, &pricing, &repository, pull_requests)
        .map_err(CliError::Outcomes)?;
    // The kind of each run is worked out over the same range as the outcomes,
    // so that every commit judged is counted under the kind of its run, and
    // every call of the range under its kind and the part of its run.
    let kinds = rules
        .map(|rules| {
            let read = ledger
                .classes(&range, rules, &pricing)
                .map_err(CliError::Classes)?;
            let states = KindStates::of(read.account(), &account, read.calls(), &pricing)?;
            Ok::<_, CliError>((states, read))
        })
        .transpose()?;
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    let output = OutcomesOutput::new(
        location,
        session.as_ref(),
        &account,
        kinds
            .as_ref()
            .map(|(states, read)| (states, read.account().rules())),
        asked.github,
        unreadable_records,
    )?;
    render(args.json, &output, OutcomesOutput::text).map(Finished::done)
}
