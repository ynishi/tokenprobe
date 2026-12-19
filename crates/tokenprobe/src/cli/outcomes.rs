//! `outcomes`: judges each commit linked to a run under an outcome definition,
//! and splits the calls by the state of their run, and with rules of
//! classification by their kind of work too (REQ-13, REQ-15, REQ-17, REQ-18,
//! REQ-20, REQ-26, REQ-27, REQ-32, REQ-35; ADR-28, ADR-81, ADR-85).
//!
//! ```text
//! --template NAME --print ─> the template's text            (no ledger opened)
//! --definition FILE | --template NAME ─> Definition         (read before the ledger,
//! --prices FILE ─> Pricing                                   by `files::read`)
//! --rules FILE | --rules-template NAME ─> ClassRules
//! --github OWNER/NAME ─> GitHubEvidence(GhCli)  | none: nothing is sent
//! --repository DIR (default: the current directory) ─> GitEvidence
//!
//! without rules:
//!   Ledger::outcomes(scope, definition, pricing, git, github) ─> ReadOutcomes
//!                                                              ─> OutcomesOutput ─> text | JSON
//! with rules (one read of the ledger):
//!   Ledger::classed_outcomes(scope, definition, rules, pricing, git, github)
//!     ─> ReadClassedOutcomes { classed, damaged }
//!        classed(): ClassedOutcomes { outcomes, rules, classified, states }
//!          ─> OutcomesOutput(outcomes, states, rules) ─> text | JSON
//!          ─> --sorted: SortedEntries::of_outcomes ─> one line a call ─> out
//! under a definition of unit `work` (ADR-111), --session refused before the
//! ledger is opened, then:
//!   ReadOutcomes::work_facts | ReadClassedOutcomes::work_facts
//!     ─> PlaceFacts, marks, declarations (read once, by the judgement, before
//!        the commits were judged; ADR-114)
//!   ReadOutcomes::work(pricing) | ReadClassedOutcomes::work(pricing) ─> WorkOutcomes
//!     (parts and split_ties: one reading of each call's place, under the
//!      definition's switch; every figure of work.parts and work.works)
//!   WorkPlaces::of(range_calls) ─> groups   (report --by work's: which pieces
//!                                            of work have a row, no figure)
//!     ─> OutcomesOutput { work, commits[].work, commits[].counted }
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: the one call of [`Ledger::outcomes`] (or, with rules,
//!   [`Ledger::classed_outcomes`]) gives every value the output writes. Which
//!   state a commit gets, which part a run's calls go to (or that the part was
//!   not observed) and what the parts add up to are the core's
//!   ([`tokenprobe::domain::outcome::OutcomeAccount`]). `--sorted` writes the
//!   entries of the same account the totals are made from, through
//!   [`super::sorted`], and needs the rules: the kind of a call is theirs.
//! - With rules the ledger is read once: the commits and the classes are of the
//!   same calls, so a write between two reads cannot move one and not the other.
//! - Everything the user wrote (the definition, the rules, the table, the name
//!   given to `--github`) is read and checked before the ledger is opened, so a
//!   file that is wrong touches no ledger.
//! - GitHub is asked only when `--github` is given; then through the user's own
//!   `gh` (REQ-35). Evidence that cannot be read is not an error: the commit is
//!   unknown, with the reason, and the exit code is 0.

use std::io::Write;
use std::path::Path;

use tokenprobe::app::ports::outcome::PullRequestEvidence;
use tokenprobe::domain::outcome::Unit;
use tokenprobe::domain::placement::DeclaredWork;
use tokenprobe::domain::work::WorkPlaces;
use tokenprobe::infra::definition::template;
use tokenprobe::infra::git::GitEvidence;
use tokenprobe::infra::github::{GhCli, GitHubEvidence, GitHubRepository};

use super::args::Args;
use super::files::{self, DefinitionAsked, Given, RulesAsked, Wanted, pricing_of};
use super::output::{ByWork, OutcomesOutput};
use super::sorted;
use super::{
    CliError, Environment, Finished, Platform, open_existing, parse_session, render, scope,
    unreadable,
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
    pub(super) rules: Option<&'a Path>,
    pub(super) rules_template: Option<&'a str>,
    /// `--sorted`: the entries instead of the totals; it needs rules.
    pub(super) sorted: bool,
}

/// Runs `outcomes`. `out` is the writer of standard output, which only
/// `--sorted` writes to.
pub(super) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    out: &mut dyn Write,
    asked: &Asked<'_>,
) -> Result<Finished, CliError> {
    if asked.print {
        let name = asked.template.ok_or(CliError::DefinitionChoice)?;
        let text = template(name).ok_or(CliError::DefinitionChoice)?;
        return Ok(Finished::done(text.to_owned()));
    }
    let session = parse_session(asked.session)?;
    let given = files::read(&Wanted {
        prices: asked.prices,
        definition: Some(DefinitionAsked {
            file: asked.definition,
            template: asked.template,
        }),
        rules: Some(RulesAsked {
            file: asked.rules,
            template: asked.rules_template,
            file_option: "--rules",
            template_option: "--rules-template",
            // The entries are sorted by rules: the argument parser refuses
            // `--sorted` without them first, and this is what is left should it
            // ever get through.
            required: asked.sorted,
        }),
    })?;
    let Given {
        table,
        definition,
        rules,
    } = given;
    let definition = definition.ok_or(CliError::DefinitionChoice)?;
    // A piece of work spans sessions: under the unit `work` what came of it is
    // not told for one session (ADR-111).
    let by_work = definition.unit() == Unit::Work;
    if by_work && session.is_some() {
        return Err(CliError::SessionUnderWorkUnit);
    }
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
    // Under the unit `work` the place facts, the marks and the declarations of
    // the whole ledger are read once, by the judgement, before the commits are
    // judged (ADR-114): what the commits and the calls are placed by, and which
    // groups `report --by work` has over the same calls. They are taken from
    // what it read; none is read here.
    let output = match rules {
        // Without rules the commits are judged and nothing is classified.
        None => {
            let read = ledger
                .outcomes(&range, &definition, &pricing, &repository, pull_requests)
                .map_err(CliError::Outcomes)?;
            let uncounted = unreadable(&ledger, read.damaged())?;
            match (read.work_facts(), read.work(&pricing)?) {
                (Some(facts), Some(outcomes)) => {
                    let declared = DeclaredWork::of(facts.marks(), facts.declarations());
                    let places = WorkPlaces::of(
                        read.account().range_calls(),
                        facts.placed(),
                        &declared,
                        facts.marks(),
                    );
                    OutcomesOutput::new(
                        location,
                        session.as_ref(),
                        read.account(),
                        None,
                        Some(&ByWork {
                            outcomes: &outcomes,
                            places: &places,
                        }),
                        asked.github,
                        uncounted,
                    )?
                }
                // Under the unit `run` nothing of work was read.
                _ => OutcomesOutput::new(
                    location,
                    session.as_ref(),
                    read.account(),
                    None,
                    None,
                    asked.github,
                    uncounted,
                )?,
            }
        }
        // With rules the kind of each run is worked out over the same calls as
        // the outcomes, in one read, so that every commit judged is counted
        // under the kind of its run, and every call of the range under its kind
        // and what became of its run (its part and its commits).
        Some(rules) => {
            let read = ledger
                .classed_outcomes(
                    &range,
                    &definition,
                    rules,
                    &pricing,
                    &repository,
                    pull_requests,
                )
                .map_err(CliError::ClassedOutcomes)?;
            let uncounted = unreadable(&ledger, read.damaged())?;
            if asked.sorted {
                // The entries of the account the totals are made from, one
                // line each; `--json` changes nothing.
                return sorted::run_outcomes(
                    out,
                    &ledger,
                    &read,
                    location.from,
                    session.as_ref(),
                    asked.github,
                    &pricing,
                    uncounted,
                );
            }
            let classed = read.classed();
            let kinds = Some((classed.states(), classed.rules()));
            match (read.work_facts(), read.work(&pricing)?) {
                // Under the unit `run` nothing of work was read.
                (None, _) | (_, None) => OutcomesOutput::new(
                    location,
                    session.as_ref(),
                    classed.outcomes(),
                    kinds,
                    None,
                    asked.github,
                    uncounted,
                )?,
                (Some(facts), Some(outcomes)) => {
                    let declared = DeclaredWork::of(facts.marks(), facts.declarations());
                    let places = WorkPlaces::of(
                        classed.outcomes().range_calls(),
                        facts.placed(),
                        &declared,
                        facts.marks(),
                    );
                    OutcomesOutput::new(
                        location,
                        session.as_ref(),
                        classed.outcomes(),
                        kinds,
                        Some(&ByWork {
                            outcomes: &outcomes,
                            places: &places,
                        }),
                        asked.github,
                        uncounted,
                    )?
                }
            }
        }
    };
    render(args.json, &output, OutcomesOutput::text).map(Finished::done)
}
