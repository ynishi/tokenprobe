//! `links`: lists which run made which commit and on what evidence, and which
//! commits are not linked and why (REQ-11, REQ-12, REQ-13, REQ-46, REQ-56;
//! ADR-77).
//!
//! ```text
//! Ledger::links(scope) ─> LinkAccount ─> LinksOutput ─> text | JSON
//!                │         the links of the range, where each commit's
//!                │         replacements lead, the readings
//!                `─ the whole ledger is read whatever `--session` says
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: the one call of [`Ledger::links`] gives every value the
//!   output writes. Which commits a session's range has and where a replacement
//!   leads are the core's
//!   ([`tokenprobe::domain::link_account::LinkAccount`]).
//! - A link that rests on an estimate is listed as one that rests on a record
//!   is, each with its strength; the reader chooses which to go by (REQ-46).
//! - The exit code is 0 whatever is found: `links` asks no question.
//!
//! # Errors
//!
//! The same as `report`'s ([`super::error`]), with `Links` for what the ledger's
//! links could not be read from.

use tokenprobe::domain::ids::SessionId;
use tokenprobe::infra::ledger::Ledger;

use super::location::Location;
use super::output::LinksOutput;
use super::{CliError, Finished, render, scope, unreadable};

/// The links of `session` (or of all sessions) in `ledger`.
pub(super) fn run(
    json: bool,
    ledger: &Ledger,
    location: Location,
    session: Option<&SessionId>,
) -> Result<Finished, CliError> {
    let read = ledger.links(&scope(session)).map_err(CliError::Links)?;
    let unreadable = unreadable(ledger, read.damaged())?;
    let output = LinksOutput::new(location, session, read.account(), unreadable);
    render(json, &output, LinksOutput::text).map(Finished::done)
}
