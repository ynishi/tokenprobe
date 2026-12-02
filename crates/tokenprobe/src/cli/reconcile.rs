//! `reconcile`: matches the calls the two paths received and lists those they
//! do not agree about, each with its reason (REQ-30, REQ-31).
//!
//! ```text
//! Ledger::calls(scope) ─> Calls ─┬─ Reconciliation::of ─────────────┬─> ReconcileOutput ─> text
//!                                │   the counts, the ratio, the     │
//!                                │   findings by kind               │
//!                                └─ Call::agrees == false ──> sorted┘
//!                                                              by run, then request id
//!
//! agreeing() == calls()  ──> exit 0        otherwise ──> exit 1
//! ```
//!
//! What this module adds to the rules of [`super`] and to the exit codes of the
//! crate doc:
//!
//! - It reads [`Reconciliation`] and [`Call::agrees`]; the exit code is decided
//!   by the counts of the [`Reconciliation`] alone, and what the ledger could
//!   not read (`unreadable_records`) does not enter it.
//! - The calls that do not agree are listed in the order of their run (the
//!   session as text, then the place in it, as `report` orders its runs), and
//!   within a run by request id, so that the same ledger prints the same
//!   output.
//!
//! # Errors
//!
//! The same as `report`'s ([`super::error`]).

use tokenprobe::domain::call::Call;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::reconcile::Reconciliation;
use tokenprobe::infra::ledger::Ledger;

use super::location::Location;
use super::output::ReconcileOutput;
use super::{CliError, EXIT_DISAGREE, EXIT_OK, Finished, render, scope};

/// Reconciles the calls of `session` (or of all sessions) in `ledger`.
pub(super) fn run(
    json: bool,
    ledger: &Ledger,
    location: Location,
    session: Option<&SessionId>,
) -> Result<Finished, CliError> {
    let calls = ledger.calls(&scope(session)).map_err(CliError::Calls)?;
    let reconciliation = Reconciliation::of(&calls);
    let mut disagreeing: Vec<&Call> = calls.iter().filter(|call| !call.agrees()).collect();
    disagreeing.sort_by(|a, b| {
        a.in_run()
            .cmp(&b.in_run())
            .then_with(|| a.request_id().cmp(b.request_id()))
    });
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    let output = ReconcileOutput::new(
        location,
        session,
        &reconciliation,
        &disagreeing,
        unreadable_records,
    )?;
    let code = if reconciliation.agreeing() == reconciliation.calls() {
        EXIT_OK
    } else {
        EXIT_DISAGREE
    };
    let text = render(json, &output, ReconcileOutput::text)?;
    Ok(Finished {
        text,
        code,
        notices: Vec::new(),
    })
}
