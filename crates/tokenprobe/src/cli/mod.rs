//! The command's code: arguments, where the ledger lives, the commands, their
//! output and their error.
//!
//! ```text
//! main ──> Args (args) ──> run ──> location::resolve ──> ledger::open
//!                             │
//!                             ├─ import: Ledger::import_transcripts ─> ImportOutput
//!                             ├─ report: Ledger::calls ─> Pricing ─> Totals::of ─> ReportOutput
//!                             │            --prices FILE ─> prices::read ─┘ (without it: no table)
//!                             ├─ reconcile: Ledger::read_calls ─> Reconciliation::of ─> ReconcileOutput
//!                             ├─ links: --estimates ─> EvidencePolicy ─┐
//!                             │         --prices FILE ─> Pricing ──────┴─ Ledger::links ─> LinksOutput
//!                             ├─ outcomes: --definition FILE | --template NAME ─> Definition ─┐
//!                             │            --prices FILE ─> Pricing ────────────────────────┤
//!                             │            --github OWNER/NAME ─> GitHubEvidence (or none) ─┤
//!                             │            --repository DIR ─> GitEvidence ─────────────────┴─┐
//!                             │              Ledger::outcomes ─> OutcomesOutput <─────────────┘
//!                             │            --template NAME --print ─> the template (no ledger)
//!                             │            --classes FILE | --classes-template NAME
//!                             │              ─> Ledger::classes ─> KindStates::of(classes, outcomes)
//!                             ├─ measure: --definition FILE | --template NAME, --session, --github, --repository
//!                             │            ─> Ledger::measure ─> MeasureReport ─> MeasureOutput
//!                             │            (exit 1 when the figures cannot be trusted)
//!                             ├─ correct: made | not-made HASH --session ID [--agent ID]
//!                             │            ─> Proposal ─> Ledger::correct ─> CorrectOutput
//!                             ├─ label: SESSION LABEL ─> Ledger::label ─> LabelOutput
//!                             ├─ classes: --rules FILE | --template NAME ─> ClassRules ─┐
//!                             │           --prices FILE ─> Pricing ─────────────────────┴─┐
//!                             │             Ledger::classes ─> ClassesOutput <────────────┘
//!                             │           --template NAME --print ─> the template (no ledger)
//!                             ├─ export: Ledger::calls ─> Pricing ─┬─ json: one line per call ─> out
//!                             │                                    └─ otel-genai: otel_genai::export
//!                             │                                         ─> one line per span ─> out
//!                             ├─ listen: Ledger::receive_events per request ─> StoppedOutput
//!                             ├─ hook: Ledger::hook(input) ─> notices (exit 0 always)
//!                             └─ setup:  SetupOutput   (no ledger)
//!                             │
//!                      output::{json | text}  ──> Finished: the text main writes to
//!                                                 standard output, the notices it
//!                                                 writes to standard error, and the
//!                                                 exit code
//! ```
//!
//! `import`, `listen` and `hook` create the ledger's directory when it is
//! missing; `report`, `reconcile`, `links`, `outcomes`, `measure`, `correct`,
//! `label`, `classes` and `export` do not, and fail when the directory does not exist. A
//! directory that exists is a ledger, empty when it holds nothing; opening it
//! lays out the ledger's own directories in it. `setup`, `outcomes --print` and
//! `classes --print` do not touch a ledger.
//!
//! The rules of this code, stated here and nowhere else:
//!
//! - Nothing here reads the environment, prints or exits: `main` reads the
//!   environment once and hands it in, and [`run`] returns the text to print,
//!   the notices for standard error and the code to exit with ([`Finished`]).
//!   Three exceptions go through what `main` hands in: the line `listen` prints
//!   when it starts to listen goes to `announce`, the lines of `export` go to the
//!   writer of standard output, so that the lines of an export are not formed
//!   into one text, and `hook` reads its one input from `input`, which is
//!   standard input.
//! - The commands call the core and format what it returns; what a call is,
//!   whether two paths agree about it, and every sum (over the calls of a
//!   report, and over the deliveries `listen` received), is the core's.
//! - Whether a cost is computed, and from which table, is decided once, by the
//!   [`Pricing`] a command makes from `--prices`; it is the core's value that
//!   says, for each scope, whether a cost was computed, how many calls were
//!   priced and how many were not and why, and which table (`ScopeCost`), and the
//!   output only writes it. The same holds for a call: what the `Pricing` made of
//!   it (`CallCost`) is what `export` writes. A command that does not take
//!   `--prices` (`reconcile`) prices nothing.
//! - Whether estimates count is decided once, by the `EvidencePolicy` that
//!   `--estimates` makes (`policy_of`), and is the one the core's `LinkAccount`
//!   says it worked under: the output writes that, and never the flag.
//! - An answer of "no" is not an error. The code of a command that was able to
//!   answer is in [`Finished`]; a [`CliError`] is only for a command that could
//!   not, and its code is always [`EXIT_COULD_NOT`].
//! - The only numbers made here are the counts of what only the command's own
//!   code sees and the core cannot: how many requests `listen` took in, how
//!   many the ledger could not take and how many it refused. They are counted,
//!   never added up from the core's figures.

mod args;
mod classes;
mod correct;
mod error;
mod export;
mod hook;
mod label;
mod links;
mod listen;
mod location;
mod measure;
mod outcomes;
mod output;
mod reconcile;
mod setup;

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

use serde::Serialize;
use tokenprobe::app::ports::Scope;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::link::links::EvidencePolicy;
use tokenprobe::domain::price::{PriceTable, Pricing};
use tokenprobe::domain::totals::Totals;
use tokenprobe::infra::ledger::{Ledger, open};
use tokenprobe::infra::prices as price_file;

pub(crate) use args::{Args, is_hook_usage_error};
pub(crate) use error::{CliError, EXIT_COULD_NOT};
pub(crate) use hook::{drain, usage_notice};
pub(crate) use location::{Environment, Platform};

use args::{Command, ExportFormat};
use location::{Location, resolve};
use output::{ImportOutput, ReportOutput, SetupOutput};

/// The exit code of a command that did what it was asked, and whose answer is
/// "yes" where it asks a question.
pub(crate) const EXIT_OK: u8 = 0;

/// The exit code of a command that answered "no"; the rule is the last one of
/// the list in the module doc, and the code's meaning is in the "Exit codes"
/// part of the crate doc.
pub(crate) const EXIT_DISAGREE: u8 = 1;

/// What a command that was able to answer leaves for `main`: the text to print
/// on standard output, ending in a line break, the notices for standard error,
/// and the code to exit with.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Finished {
    /// The text for standard output; empty for a command that wrote its output
    /// to the writer it was given (`export`).
    pub(crate) text: String,
    /// What the command has to say besides its answer, a sentence each, without
    /// a line break. `main` writes each as a line of standard error, after the
    /// output, as `tokenprobe: notice: <sentence>`. A notice is not an error: it
    /// does not change the code.
    pub(crate) notices: Vec<String>,
    /// The exit code: [`EXIT_OK`] or [`EXIT_DISAGREE`].
    pub(crate) code: u8,
}

impl Finished {
    /// A command that did what it was asked, with nothing more to say.
    fn done(text: String) -> Self {
        Self {
            text,
            notices: Vec::new(),
            code: EXIT_OK,
        }
    }
}

/// Runs the command `args` asks for and returns what it prints on standard
/// output, ending in a line break, with the code to exit with.
///
/// `announce` is how a command that runs for a long time says something before
/// it ends: it prints the text it is given at once. Only `listen` calls it, once.
///
/// `out` is the writer of standard output that the second exception of the
/// rules above names, and `input` is the reader of standard input that the third
/// names, which only `hook` reads.
pub(crate) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    announce: &mut dyn FnMut(&str) -> Result<(), CliError>,
    out: &mut dyn Write,
    input: &mut dyn Read,
) -> Result<Finished, CliError> {
    match &args.command {
        Command::Hook => Ok(hook::run(
            args.ledger.as_deref(),
            environment,
            platform,
            input,
        )),
        Command::Listen { port } => {
            let location = resolve(args.ledger.as_deref(), environment, platform)?;
            let ledger = open_ledger(&location)?;
            listen::run(args.json, *port, location, ledger, announce).map(Finished::done)
        }
        Command::Setup { port, .. } => {
            render(args.json, &setup::run(*port)?, SetupOutput::text).map(Finished::done)
        }
        Command::Import { path } => {
            let location = resolve(args.ledger.as_deref(), environment, platform)?;
            let ledger = open_ledger(&location)?;
            let output = import(&ledger, location, path)?;
            render(args.json, &output, ImportOutput::text).map(Finished::done)
        }
        Command::Report { session, prices } => {
            let session = parse_session(session.as_deref())?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            let output = report(&ledger, location, session.as_ref(), prices.as_deref())?;
            render(args.json, &output, ReportOutput::text).map(Finished::done)
        }
        Command::Reconcile { session } => {
            let session = parse_session(session.as_deref())?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            reconcile::run(args.json, &ledger, location, session.as_ref())
        }
        Command::Links {
            session,
            estimates,
            prices,
        } => {
            let session = parse_session(session.as_deref())?;
            // The table is read before the ledger is opened, so that a table
            // that is wrong is refused before the ledger is touched.
            let table = read_table(prices.as_deref())?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            links::run(
                args.json,
                &ledger,
                location,
                session.as_ref(),
                policy_of(*estimates),
                &pricing_of(table.as_ref()),
            )
        }
        Command::Outcomes {
            definition,
            template,
            print,
            session,
            prices,
            repository,
            github,
            classes,
            classes_template,
        } => outcomes::run(
            args,
            environment,
            platform,
            &outcomes::Asked {
                definition: definition.as_deref(),
                template: template.as_deref(),
                print: *print,
                session: session.as_deref(),
                prices: prices.as_deref(),
                repository: repository.as_deref(),
                github: github.as_deref(),
                classes: classes.as_deref(),
                classes_template: classes_template.as_deref(),
            },
        ),
        Command::Measure {
            definition,
            template,
            session,
            repository,
            github,
        } => measure::run(
            args,
            environment,
            platform,
            &measure::Asked {
                definition: definition.as_deref(),
                template: template.as_deref(),
                session: session.as_deref(),
                repository: repository.as_deref(),
                github: github.as_deref(),
            },
        ),
        Command::Label { session, label } => {
            // The words are checked before the ledger is opened, so that an id
            // that is wrong touches no ledger.
            let (session, text) = label::words_of(session, label)?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            label::run(args.json, &ledger, location, session, text)
        }
        Command::Classes {
            rules,
            template,
            print,
            session,
            prices,
        } => classes::run(
            args,
            environment,
            platform,
            &classes::Asked {
                rules: rules.as_deref(),
                template: template.as_deref(),
                print: *print,
                session: session.as_deref(),
                prices: prices.as_deref(),
            },
        ),
        Command::Correct { says } => {
            // The words are checked before the ledger is opened, so that a hash
            // or an id that is wrong touches no ledger.
            let proposal = correct::proposal_of(says)?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            correct::run(args.json, &ledger, location, proposal)
        }
        Command::Export {
            format,
            session,
            prices,
        } => {
            let session = parse_session(session.as_deref())?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            // `--json` changes nothing: an export is always JSON.
            match format {
                ExportFormat::Json => export::run(
                    out,
                    &ledger,
                    location.from,
                    session.as_ref(),
                    prices.as_deref(),
                ),
                ExportFormat::OtelGenai => {
                    export::run_otel_genai(out, &ledger, session.as_ref(), prices.as_deref())
                }
            }
        }
    }
}

/// The session id given to `--session`, found valid before the ledger is
/// touched.
fn parse_session(session: Option<&str>) -> Result<Option<SessionId>, CliError> {
    session
        .map(SessionId::try_from)
        .transpose()
        .map_err(CliError::Session)
}

/// The calls of one session, or of all.
fn scope(session: Option<&SessionId>) -> Scope {
    match session {
        None => Scope::All,
        Some(id) => Scope::Session(id.clone()),
    }
}

/// Where the ledger is and the ledger itself, for a command that reads one and
/// creates none: it fails when the directory does not exist.
fn open_existing(
    args: &Args,
    environment: &Environment,
    platform: Platform,
) -> Result<(Location, Ledger), CliError> {
    let location = resolve(args.ledger.as_deref(), environment, platform)?;
    require_directory(&location)?;
    let ledger = open_ledger(&location)?;
    Ok((location, ledger))
}

/// Fails when the ledger's directory does not exist, so that a report creates
/// nothing. A directory that exists is a ledger, empty when it holds nothing.
fn require_directory(location: &Location) -> Result<(), CliError> {
    match fs::metadata(&location.path) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(CliError::NoLedger {
            path: location.path.clone(),
        }),
        Err(source) => Err(CliError::Check {
            path: location.path.clone(),
            source,
        }),
    }
}

fn open_ledger(location: &Location) -> Result<Ledger, CliError> {
    open(&location.path).map_err(|source| CliError::Open {
        path: location.path.clone(),
        source,
    })
}

fn import(ledger: &Ledger, location: Location, path: &Path) -> Result<ImportOutput, CliError> {
    let report = ledger
        .import_transcripts(path)
        .map_err(|source| CliError::Import {
            path: path.to_path_buf(),
            source,
        })?;
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    Ok(ImportOutput::new(location, &report, unreadable_records))
}

fn report(
    ledger: &Ledger,
    location: Location,
    session: Option<&SessionId>,
    prices: Option<&Path>,
) -> Result<ReportOutput, CliError> {
    // The table is read before the calls, so that a table that is wrong is
    // refused before the ledger is read, and is read once.
    let table = read_table(prices)?;
    let calls = ledger.calls(&scope(session)).map_err(CliError::Calls)?;
    let totals = Totals::of(&calls, &pricing_of(table.as_ref()))?;
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    Ok(ReportOutput::new(
        location,
        session,
        &totals,
        unreadable_records,
    )?)
}

/// The price table at `prices`, read once, or none when no file was given: the
/// one entrance of `--prices`, for every command that takes it.
fn read_table(prices: Option<&Path>) -> Result<Option<PriceTable>, CliError> {
    Ok(prices.map(price_file::read).transpose()?)
}

/// Whether a cost is computed in this run, and from which table: made once
/// from what [`read_table`] returned.
fn pricing_of(table: Option<&PriceTable>) -> Pricing<'_> {
    match table {
        None => Pricing::NoTable,
        Some(table) => Pricing::Table(table),
    }
}

/// Whether estimates count in this run: made once from `--estimates`, and the
/// one place the flag becomes a policy. Without the flag only a record counts
/// (ADR-11).
fn policy_of(estimates: bool) -> EvidencePolicy {
    if estimates {
        EvidencePolicy::WithEstimates
    } else {
        EvidencePolicy::RecordsOnly
    }
}

/// The output as one JSON document, or as text, with a final line break.
fn render<T: Serialize>(
    json: bool,
    output: &T,
    text: impl FnOnce(&T) -> String,
) -> Result<String, CliError> {
    let mut rendered = if json {
        serde_json::to_string(output).map_err(CliError::Json)?
    } else {
        text(output)
    };
    rendered.push('\n');
    Ok(rendered)
}
