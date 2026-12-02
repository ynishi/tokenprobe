//! The command's code: arguments, where the ledger lives, the commands, their
//! output and their error.
//!
//! ```text
//! main ──> Args (args) ──> run ──> location::resolve ──> ledger::open
//!                             │
//!                             ├─ import: Ledger::import_transcripts ─> ImportOutput
//!                             ├─ report: Ledger::calls ─> Totals::of ─> ReportOutput
//!                             ├─ listen: Ledger::receive_events per request ─> StoppedOutput
//!                             └─ setup:  SetupOutput   (no ledger)
//!                             │
//!                      output::{json | text}  ──> the text main writes to standard output
//! ```
//!
//! `import` and `listen` create the ledger's directory when it is missing;
//! `report` does not, and fails when the directory does not exist. A directory
//! that exists is a ledger, empty when it holds nothing; opening it lays out the
//! ledger's own directories in it. `setup` does not touch a ledger.
//!
//! The rules of this code, stated here and nowhere else:
//!
//! - Nothing here reads the environment, prints or exits: `main` reads the
//!   environment once and hands it in, and [`run`] returns the text to print.
//!   The one exception is the line `listen` prints when it starts to listen: it
//!   is handed to the `announce` function `main` gave [`run`], which prints it
//!   at once, and the rest is returned when `listen` stops.
//! - The commands call the core and format what it returns; what a call is, and
//!   every sum (over the calls of a report, and over the deliveries `listen`
//!   received), is the core's.
//! - The only numbers made here are the counts of what only the command's own
//!   code sees and the core cannot: how many requests `listen` took in, how
//!   many the ledger could not take and how many it refused. They are counted,
//!   never added up from the core's figures.

mod args;
mod error;
mod listen;
mod location;
mod output;
mod setup;

use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;
use tokenprobe::app::ports::Scope;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::totals::Totals;
use tokenprobe::infra::ledger::{Ledger, open};

pub(crate) use args::Args;
pub(crate) use error::{CliError, EXIT_COULD_NOT};
pub(crate) use location::{Environment, Platform};

use args::Command;
use location::{Location, resolve};
use output::{ImportOutput, ReportOutput, SetupOutput};

/// Runs the command `args` asks for and returns what it prints on standard
/// output, ending in a line break.
///
/// `announce` is how a command that runs for a long time says something before
/// it ends: it prints the text it is given at once. Only `listen` calls it, once.
pub(crate) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    announce: &mut dyn FnMut(&str) -> Result<(), CliError>,
) -> Result<String, CliError> {
    match &args.command {
        Command::Listen { port } => {
            let location = resolve(args.ledger.as_deref(), environment, platform)?;
            let ledger = open_ledger(&location)?;
            listen::run(args.json, *port, location, ledger, announce)
        }
        Command::Setup { port, .. } => render(args.json, &setup::run(*port), SetupOutput::text),
        Command::Import { path } => {
            let location = resolve(args.ledger.as_deref(), environment, platform)?;
            let ledger = open_ledger(&location)?;
            let output = import(&ledger, location, path)?;
            render(args.json, &output, ImportOutput::text)
        }
        Command::Report { session } => {
            // A session id the ledger refuses is found before the ledger is
            // touched.
            let session = session
                .as_deref()
                .map(SessionId::try_from)
                .transpose()
                .map_err(CliError::Session)?;
            let location = resolve(args.ledger.as_deref(), environment, platform)?;
            require_directory(&location)?;
            let ledger = open_ledger(&location)?;
            let output = report(&ledger, location, session.as_ref())?;
            render(args.json, &output, ReportOutput::text)
        }
    }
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
) -> Result<ReportOutput, CliError> {
    let scope = match session {
        None => Scope::All,
        Some(id) => Scope::Session(id.clone()),
    };
    let calls = ledger.calls(&scope).map_err(CliError::Calls)?;
    let totals = Totals::of(&calls)?;
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    Ok(ReportOutput::new(
        location,
        session,
        &totals,
        unreadable_records,
    )?)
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
