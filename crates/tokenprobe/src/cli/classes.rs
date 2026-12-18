//! `classes`: puts each call in a kind of work and in direct or indirect, under
//! rules of classification, and splits the calls by each (REQ-22, REQ-23,
//! REQ-25, REQ-35; ADR-27, ADR-85).
//!
//! ```text
//! --template NAME --print ─> the template's text        (no ledger opened)
//! --rules FILE | --template NAME ─> ClassRules          (read before the ledger,
//! --prices FILE ─> Pricing                                by `files::read`)
//! Ledger::classes(scope, rules, pricing) ─> ReadClasses ─┬─ ClassesOutput ─> text | JSON
//!   (the account, which holds the calls, the kind sources,  └─ --sorted: SortedEntries::of
//!    the current label of each session, the damaged files)      ─> one line a call ─> out
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: which kind and which share a call has (or that it was
//!   not observed), the kind of a run, and what the parts add up to are the
//!   core's ([`tokenprobe::domain::classify::ClassAccount`]). `--sorted` writes
//!   the entries of the same account the totals are made from, through
//!   [`super::sorted`], and nothing else.
//! - Everything the user wrote (the rules, the table) is read and checked
//!   before the ledger is opened, so a file that is wrong touches no ledger.
//! - The rules are read by `files::read`, the one entrance of a file or a
//!   template of rules, for `classes` and for `outcomes --rules`.

use std::io::Write;
use std::path::Path;

use tokenprobe::infra::classes::template;

use super::args::Args;
use super::files::{self, Given, RulesAsked, Wanted, pricing_of};
use super::output::ClassesOutput;
use super::sorted;
use super::{
    CliError, Environment, Finished, Platform, open_existing, parse_session, render, scope,
    unreadable,
};

/// What `classes` was asked.
pub(super) struct Asked<'a> {
    pub(super) rules: Option<&'a Path>,
    pub(super) template: Option<&'a str>,
    pub(super) print: bool,
    pub(super) session: Option<&'a str>,
    pub(super) prices: Option<&'a Path>,
    /// `--sorted`: the entries instead of the totals.
    pub(super) sorted: bool,
}

/// The refusal of a choice of neither or both, in the words of the options of
/// `classes`.
fn refused() -> CliError {
    CliError::RulesChoice {
        file: "--rules",
        template: "--template",
    }
}

/// Runs `classes`. `out` is the writer of standard output, which only `--sorted`
/// writes to.
pub(super) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    out: &mut dyn Write,
    asked: &Asked<'_>,
) -> Result<Finished, CliError> {
    if asked.print {
        let text = asked.template.and_then(template).ok_or_else(refused)?;
        return Ok(Finished::done(text.to_owned()));
    }
    let session = parse_session(asked.session)?;
    let given = files::read(&Wanted {
        prices: asked.prices,
        definition: None,
        rules: Some(RulesAsked {
            file: asked.rules,
            template: asked.template,
            file_option: "--rules",
            template_option: "--template",
            required: true,
        }),
    })?;
    let Given { table, rules, .. } = given;
    let pricing = pricing_of(table.as_ref());
    let rules = rules.ok_or_else(refused)?;
    let (location, ledger) = open_existing(args, environment, platform)?;
    let read = ledger
        .classes(&scope(session.as_ref()), rules, &pricing)
        .map_err(CliError::Classes)?;
    let uncounted = unreadable(&ledger, read.damaged())?;
    if asked.sorted {
        // The entries of the account the totals are made from, one line each;
        // `--json` changes nothing.
        return sorted::run_classes(
            out,
            &ledger,
            &read,
            location.from,
            session.as_ref(),
            &pricing,
            uncounted,
        );
    }
    let output = ClassesOutput::new(location, session.as_ref(), &read, uncounted)?;
    render(args.json, &output, ClassesOutput::text).map(Finished::done)
}
