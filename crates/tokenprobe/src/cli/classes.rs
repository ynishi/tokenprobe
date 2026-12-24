//! `classes`: puts each call in a kind of work and in direct or indirect, under
//! rules of classification, and writes the calls so sorted, a line each
//! (REQ-22, REQ-23, REQ-25, REQ-35, REQ-56; ADR-27, ADR-134).
//!
//! ```text
//! --template NAME --print ─> the template's text        (no ledger opened)
//! --sorted
//!   --rules FILE | --template NAME ─> ClassRules        (read before the ledger,
//!                                                        by `files::rules_of`)
//!   Ledger::classes(scope, rules) ─> ReadClasses        (the account, which holds the
//!     ─> sorted::run ─> one line a call ─> out           calls, the kind sources, the
//!                                                        damaged files)
//! ```
//!
//! It decides nothing: which kind and which share a call has (or that it was not
//! observed) are the core's
//! ([`tokenprobe::domain::classify::ClassAccount`]), and [`super::sorted`]
//! writes them.

use std::io::Write;
use std::path::Path;

use tokenprobe::infra::classes::template;

use super::args::Args;
use super::{
    CliError, Environment, Finished, Platform, files, open_existing, parse_session, scope, sorted,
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
    if asked.print {
        let text = asked
            .template
            .and_then(template)
            .ok_or(CliError::RulesChoice)?;
        return Ok(Finished::done(text.to_owned()));
    }
    let session = parse_session(asked.session)?;
    let rules = files::rules_of(asked.rules, asked.template)?;
    let (location, ledger) = open_existing(args, environment, platform)?;
    let read = ledger
        .classes(&scope(session.as_ref()), rules)
        .map_err(CliError::Classes)?;
    let unreadable = unreadable(&ledger, read.damaged())?;
    sorted::run(
        out,
        &ledger,
        &read,
        location.from,
        session.as_ref(),
        unreadable,
    )
}
