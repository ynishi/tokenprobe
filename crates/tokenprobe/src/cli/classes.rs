//! `classes`: gives each call an account of a chart, under rules of
//! classification, and writes the calls so sorted, a line each (REQ-22, REQ-23,
//! REQ-25, REQ-35, REQ-50, REQ-56; ADR-27, ADR-134, ADR-147).
//!
//! ```text
//! --sorted
//!   --rules FILE    ─> WrittenRules ─> the ledger opened ─┐
//!   --template NAME ─> the ledger opened                  │
//!                      ─> Ledger::rules_template ─────────┴─> Ledger::class_rules
//!   Ledger::classes(scope, rules) ─> ReadClasses        (the account, which holds the
//!     ─> sorted::run ─> one line a call ─> out           calls, the kind sources, the
//!                                                        damaged files)
//! --template NAME --print ─> the template's text, for the chart the ledger uses, or
//!                            for the provided one where there is no ledger
//! ```
//!
//! A file of rules is read before the ledger is opened, so that one that is
//! wrong touches no ledger and is told whatever the ledger is.
//!
//! It decides nothing: which account a call has, or that it was not observed, is
//! the core's ([`tokenprobe::domain::classify::ClassAccount`]), and
//! [`super::sorted`] writes it.

use std::io::Write;
use std::path::Path;

use tokenprobe::app::charts::ChartError;
use tokenprobe::domain::chart::Lineage;
use tokenprobe::infra::chart_file::provided;
use tokenprobe::infra::classes::{self as rules_file, template};
use tokenprobe::infra::ledger::{Ledger, RulesTemplate};

use super::args::Args;
use super::location::LocationError;
use super::{
    CliError, Environment, Finished, Platform, open_existing, parse_session, scope, sorted,
    unreadable,
};

/// What `classes` was asked.
pub(super) struct Asked<'a> {
    pub(super) rules: Option<&'a Path>,
    pub(super) template: Option<&'a str>,
    /// `--print`: the template instead of the calls.
    pub(super) print: bool,
    pub(super) session: Option<&'a str>,
}

/// Runs `classes`. `out` is the writer of standard output, which the lines are
/// written to; `--json` changes nothing.
pub(super) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    out: &mut dyn Write,
    asked: &Asked<'_>,
) -> Result<Finished, CliError> {
    let session = parse_session(asked.session)?;
    if asked.print {
        let name = asked.template.ok_or(CliError::RulesChoice)?;
        return print(args, environment, platform, name);
    }
    let written = asked.rules.map(rules_file::read).transpose()?;
    let (location, ledger) = open_existing(args, environment, platform)?;
    let mut notices = Vec::new();
    let written = match (written, asked.template) {
        (Some(written), None) => {
            let used = ledger.used_chart().map_err(unread)?;
            if used != written.chart {
                notices.push(format!(
                    "the rules name the chart {}, and the ledger uses the chart {used}; the calls \
                     are given accounts of the chart the rules name",
                    written.chart
                ));
            }
            written
        }
        (None, Some(name)) => {
            let template = template_of(&ledger, name)?;
            notices.extend(cut_notice(&template));
            let label = format!("the template {name}");
            rules_file::rules_of(Path::new(&label), template.text.as_bytes())?
        }
        // The parser gives one of them.
        _ => return Err(CliError::RulesChoice),
    };
    let rules = ledger.class_rules(written).map_err(CliError::RulesChart)?;
    let read = ledger
        .classes(&scope(session.as_ref()), rules)
        .map_err(CliError::Classes)?;
    let unreadable = unreadable(&ledger, read.damaged())?;
    let mut finished = sorted::run(
        out,
        &ledger,
        &read,
        location.from,
        session.as_ref(),
        unreadable,
    )?;
    finished.notices.extend(notices);
    Ok(finished)
}

fn unread(source: ChartError) -> CliError {
    CliError::Chart {
        what: "the ledger's charts cannot be read",
        source,
    }
}

/// What is left out of a template whose chart was copied from one the ledger
/// does not have.
fn cut_notice(template: &RulesTemplate) -> Option<String> {
    template.cut.map(|chart| {
        format!(
            "the chart in use comes from a copy of the chart {chart}, which this ledger does not \
             have in the version copied, so the template has no row that reads the agent or the \
             purpose; take that chart in with `tokenprobe chart import`"
        )
    })
}

/// The template `name` for the chart the ledger uses.
fn template_of(ledger: &Ledger, name: &str) -> Result<RulesTemplate, CliError> {
    ledger
        .rules_template(name)
        .map_err(unread)?
        .ok_or(CliError::RulesChoice)
}

/// The template `name` to start rules from. Rules can be written before there is
/// a ledger, which would use the provided chart.
fn print(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    name: &str,
) -> Result<Finished, CliError> {
    let why = match open_existing(args, environment, platform) {
        Ok((_, ledger)) => {
            let template = template_of(&ledger, name)?;
            let mut finished = Finished::done(template.text.clone());
            finished.notices.extend(cut_notice(&template));
            return Ok(finished);
        }
        Err(CliError::NotALedger { path }) => format!("{} is not a ledger", path.display()),
        Err(CliError::Location(LocationError::Unresolved { .. })) => {
            "no ledger is named and there is no default place for one".to_owned()
        }
        Err(error) => return Err(error),
    };
    let chart = provided()?;
    let id = chart.id();
    let lineage = Lineage::of(chart, |_| Ok::<_, CliError>(None))?;
    let text = template(name, id, &lineage).ok_or(CliError::RulesChoice)?;
    let mut finished = Finished::done(text);
    finished.notices.push(format!(
        "{why}, so the template is the one for the chart tokenprobe provides"
    ));
    Ok(finished)
}
