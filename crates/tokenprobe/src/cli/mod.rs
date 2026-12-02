//! The command's code: arguments, where the ledger lives, the two commands,
//! their output and their error.
//!
//! ```text
//! main ──> Args (args) ──> run ──> location::resolve ──> ledger::open
//!                             │
//!                             ├─ import: Ledger::import_transcripts ─> ImportOutput
//!                             └─ report: Ledger::calls ─> Totals::of ─> ReportOutput
//!                             │
//!                      output::{json | text}  ──> the text main writes to standard output
//! ```
//!
//! `import` creates the ledger's directory when it is missing; `report` does
//! not, and fails when the directory does not exist. A directory that exists is
//! a ledger, empty when it holds nothing; opening it lays out the ledger's
//! own directories in it.
//!
//! Nothing here reads the environment or prints: `main` reads the environment
//! once and hands it in, and [`run`] returns the text to print. The commands
//! call the core and format what it returns; what a call is, and every sum, is
//! the core's.

mod args;
mod error;
mod location;
mod output;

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
use output::{ImportOutput, ReportOutput};

/// Runs the command `args` asks for and returns what it prints on standard
/// output, ending in a line break.
pub(crate) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
) -> Result<String, CliError> {
    match &args.command {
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
        &calls,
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
