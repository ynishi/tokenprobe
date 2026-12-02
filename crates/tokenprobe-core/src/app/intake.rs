//! Intake: the one step both [`import`](super::import::import) and
//! [`receive`](super::receive::receive) end in. It records the inputs an adapter
//! could not read and hands the facts it did read to
//! [`ingest`](super::ingest::ingest) (ADR-42, REQ-31).
//!
//! ```text
//! inputs ── clock.now() once ──> Envelope ──> unreadable_log.record (each, in order)
//! facts  ──────────────────────────────────> ingest(...) ──> IngestReport
//!                                   both counted ──> Taken { ingest, unreadable, without_prompt }
//! ```
//!
//! Invariants: the inputs are recorded before any fact is ingested, under one
//! reading of the clock, and the clock is not read when there are none; no
//! judgement is made about a fact (that is [`ingest`](super::ingest::ingest)'s).
//!
//! # Errors
//!
//! [`IntakeError`] wraps the errors of [`ingest`](super::ingest::ingest), of the
//! unreadable log and of the clock; the `Errors` section of
//! [`super::ports`] says how to fix each. What was recorded or stored before a
//! failure stays.

use crate::app::ingest::{IngestError, IngestReport, ingest};
use crate::app::ports::{
    AdapterId, Clock, ClockError, DifferingLog, Envelope, FactStore, IdSource, StoreError,
    UnreadableInput, UnreadableLog,
};
use crate::domain::observation::Fact;

/// Why taking a batch in stopped.
#[derive(Debug, thiserror::Error)]
pub(super) enum IntakeError {
    /// The facts could not be received.
    #[error(transparent)]
    Ingest(#[from] IngestError),
    /// The unreadable log failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
}

/// The ports a batch is taken in through, and the adapter it is taken in as.
pub(super) struct Ports<'a> {
    pub(super) store: &'a dyn FactStore,
    pub(super) differing: &'a dyn DifferingLog,
    pub(super) unreadable: &'a dyn UnreadableLog,
    pub(super) ids: &'a dyn IdSource,
    pub(super) clock: &'a dyn Clock,
    pub(super) adapter: &'a AdapterId,
}

/// What taking a batch in came to.
pub(super) struct Taken {
    pub(super) ingest: IngestReport,
    pub(super) unreadable: u64,
    pub(super) without_prompt: u64,
}

/// Records every input in `inputs`, then ingests `facts`.
pub(super) fn take_in(
    facts: Vec<Fact>,
    inputs: Vec<UnreadableInput>,
    ports: &Ports<'_>,
) -> Result<Taken, IntakeError> {
    let mut recorded: u64 = 0;
    if !inputs.is_empty() {
        let envelope = Envelope::new(ports.clock.now()?, ports.adapter.clone());
        for input in &inputs {
            ports.unreadable.record(input, &envelope)?;
            // One step per input met: the count cannot reach `u64::MAX`.
            recorded = recorded.saturating_add(1);
        }
    }

    let mut without_prompt: u64 = 0;
    for fact in &facts {
        if fact.prompt().is_absent() {
            // One step per fact: the count cannot reach `u64::MAX`.
            without_prompt = without_prompt.saturating_add(1);
        }
    }

    let ingest = ingest(
        ports.store,
        ports.differing,
        ports.ids,
        ports.clock,
        ports.adapter,
        facts,
    )?;
    Ok(Taken {
        ingest,
        unreadable: recorded,
        without_prompt,
    })
}
