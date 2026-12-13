//! `classes`: puts each call in a kind of work and in direct or indirect, under
//! rules of classification, and splits the calls by each (REQ-22, REQ-23,
//! REQ-25, REQ-35; ADR-27).
//!
//! ```text
//! --template NAME --print ─> the template's text        (no ledger opened)
//! --rules FILE | --template NAME ─> ClassRules          (read before the ledger)
//! --prices FILE ─> Pricing                              (read before the ledger)
//! Ledger::classes(scope, rules, pricing) ─> ReadClasses ─> ClassesOutput ─> text | JSON
//!   (the account, the kind sources, the current label of each session)
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: which kind and which share a call has, the kind of a
//!   run, and what the parts add up to are the core's
//!   ([`tokenprobe::domain::classify::ClassAccount`]).
//! - Everything the user wrote (the rules, the table) is read and checked
//!   before the ledger is opened, so a file that is wrong touches no ledger.
//! - [`rules_of`] is the one entrance of a file or a template of rules, for
//!   `classes` and for `outcomes --classes`.

use std::path::Path;

use tokenprobe::domain::classify::ClassRules;
use tokenprobe::infra::classes::{self as classes_file, template};

use super::args::Args;
use super::output::ClassesOutput;
use super::{
    CliError, Environment, Finished, Platform, open_existing, parse_session, pricing_of,
    read_table, render, scope,
};

/// What `classes` was asked.
pub(super) struct Asked<'a> {
    pub(super) rules: Option<&'a Path>,
    pub(super) template: Option<&'a str>,
    pub(super) print: bool,
    pub(super) session: Option<&'a str>,
    pub(super) prices: Option<&'a Path>,
}

/// The options that name the rules, for the words of a refusal.
pub(super) struct RulesOptions {
    pub(super) file: &'static str,
    pub(super) template: &'static str,
}

impl RulesOptions {
    /// The refusal of a choice of neither or both.
    fn refused(&self) -> CliError {
        CliError::RulesChoice {
            file: self.file,
            template: self.template,
        }
    }
}

/// The options of `classes`.
const CLASSES_OPTIONS: RulesOptions = RulesOptions {
    file: "--rules",
    template: "--template",
};

/// The rules asked for: the file, or the template named, read by the one reader
/// of rules; none when neither is given and `required` is false.
pub(super) fn rules_of(
    file: Option<&Path>,
    name: Option<&str>,
    options: &RulesOptions,
    required: bool,
) -> Result<Option<ClassRules>, CliError> {
    let choice = || options.refused();
    match (file, name) {
        (Some(path), None) => Ok(Some(classes_file::read(path)?)),
        (None, Some(name)) => {
            let text = template(name).ok_or_else(choice)?;
            let label = format!("the template {name}");
            Ok(Some(classes_file::rules_of(
                Path::new(&label),
                text.as_bytes(),
            )?))
        }
        (None, None) if !required => Ok(None),
        _ => Err(choice()),
    }
}

/// Runs `classes`.
pub(super) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    asked: &Asked<'_>,
) -> Result<Finished, CliError> {
    if asked.print {
        let text = asked
            .template
            .and_then(template)
            .ok_or_else(|| CLASSES_OPTIONS.refused())?;
        return Ok(Finished::done(text.to_owned()));
    }
    let session = parse_session(asked.session)?;
    let rules = rules_of(asked.rules, asked.template, &CLASSES_OPTIONS, true)?
        .ok_or_else(|| CLASSES_OPTIONS.refused())?;
    let table = read_table(asked.prices)?;
    let (location, ledger) = open_existing(args, environment, platform)?;
    let read = ledger
        .classes(&scope(session.as_ref()), rules, &pricing_of(table.as_ref()))
        .map_err(CliError::Classes)?;
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    let output = ClassesOutput::new(location, session.as_ref(), &read, unreadable_records)?;
    render(args.json, &output, ClassesOutput::text).map(Finished::done)
}
