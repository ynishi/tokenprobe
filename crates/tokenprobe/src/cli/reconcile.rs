//! `reconcile`: matches the calls the two paths received and lists those they
//! do not agree about, each with its reason, and those they agree about with
//! something to tell or that the record does not carry (REQ-30, REQ-31).
//!
//! ```text
//! Ledger::read_calls(scope) ─> Calls ─┬─ Reconciliation::of ───────────────┬─> ReconcileOutput ─> text
//!                  └─ kind_sources ───│   the counts, the ratio, the       │   (kind_sources
//!                                     │   findings by kind                 │    written as they are)
//!                                     ├─ Call::standing().verdict() ───────┤
//!                                     │   is Disagree ──> not_agreeing     │
//!                                     └─ Call::standing().is_noted() ──────┘
//!                                         ──> noted         (each sorted by run, then request id)
//!
//! Reconciliation::verdict()  Agree ──> exit 0        Disagree ──> exit 1
//! ```
//!
//! What this module adds to the rules of [`super`] and to the exit codes of the
//! crate doc:
//!
//! - It reads [`Reconciliation`] and [`Call::standing`]; the exit code is the
//!   [`Verdict`] of the [`Reconciliation`] written as a code, and what the
//!   ledger could not read (`unreadable_records`) does not enter it.
//! - The calls are listed in the order of their run (the session as text, then
//!   the place in it, as `report` orders its runs), and within a run by request
//!   id, so that the same ledger prints the same output. Which list a call is
//!   in follows from its standing alone.
//!
//! # Errors
//!
//! The same as `report`'s ([`super::error`]).

use tokenprobe::domain::call::{Call, Verdict};
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::reconcile::Reconciliation;
use tokenprobe::infra::ledger::Ledger;

use super::location::Location;
use super::output::ReconcileOutput;
use super::{CliError, EXIT_DISAGREE, EXIT_OK, Finished, render, scope};

/// The calls whose standing `keep` holds for, in the order of their run and
/// within a run by request id.
fn listed<'a>(calls: &'a [&'a Call], keep: impl Fn(&Call) -> bool) -> Vec<&'a Call> {
    let mut found: Vec<&Call> = calls.iter().copied().filter(|call| keep(call)).collect();
    found.sort_by(|a, b| {
        a.in_run()
            .cmp(&b.in_run())
            .then_with(|| a.request_id().cmp(b.request_id()))
    });
    found
}

/// Reconciles the calls of `session` (or of all sessions) in `ledger`.
pub(super) fn run(
    json: bool,
    ledger: &Ledger,
    location: Location,
    session: Option<&SessionId>,
) -> Result<Finished, CliError> {
    let read = ledger
        .read_calls(&scope(session))
        .map_err(CliError::Calls)?;
    let reconciliation = Reconciliation::of(read.calls());
    let all: Vec<&Call> = read.calls().iter().collect();
    let not_agreeing = listed(&all, |call| call.standing().verdict() == Verdict::Disagree);
    let noted = listed(&all, |call| call.standing().is_noted());
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    let output = ReconcileOutput::new(
        location,
        session,
        read.kind_sources(),
        &reconciliation,
        &not_agreeing,
        &noted,
        unreadable_records,
    )?;
    let code = match reconciliation.verdict() {
        Verdict::Agree => EXIT_OK,
        Verdict::Disagree => EXIT_DISAGREE,
    };
    let text = render(json, &output, ReconcileOutput::text)?;
    Ok(Finished {
        text,
        code,
        notices: Vec::new(),
    })
}
