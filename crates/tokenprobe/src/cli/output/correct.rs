//! What `correct` prints: [`CorrectOutput`], as JSON and as text (REQ-14,
//! REQ-27; ADR-38, ADR-78).
//!
//! ```text
//! CorrectOutcome ──CorrectOutput::new──> CorrectOutput ──┬─ serde_json ──> one JSON document
//!   Kept(kept)         "kept": "new"                      └─ text()      ──> labelled lines
//!   AlreadyKept(kept)  "kept": "already"
//!   kept: the correction as the ledger holds it, written as `links` writes a
//!         correction (`CorrectionOutput`)
//! ```
//!
//! What this module adds to the rules of [`super`]: it decides nothing. Which
//! of the two the outcome was is the core's, and the correction is written as
//! the core says it, with the key and the time the ledger holds, which for an
//! `already` is those of the correction that was kept first. The time is a
//! `Moment`, stated by `conventions.time`.

use serde::Serialize;
use tokenprobe::app::correction::CorrectOutcome;

use super::links::CorrectionOutput;
use super::{Location, TimeConvention, ledger_line};

/// The version of the document of `correct`: 2, since `made_at` of the
/// correction is RFC 3339 in UTC and no longer nanoseconds (ADR-92).
const CORRECT_VERSION: u8 = 2;

/// The result of `correct`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CorrectOutput {
    v: u8,
    ledger: Location,
    kept: &'static str,
    conventions: TimeConvention,
    correction: CorrectionOutput,
    /// Whether the text says the correction was kept before, from the same
    /// value as `kept`.
    #[serde(skip)]
    already: bool,
}

impl CorrectOutput {
    /// The output of a correction that came to `outcome`.
    pub(crate) fn new(location: Location, outcome: &CorrectOutcome) -> Self {
        let (kept, already, correction) = match outcome {
            CorrectOutcome::Kept(kept) => ("new", false, kept),
            CorrectOutcome::AlreadyKept(kept) => ("already", true, kept),
        };
        Self {
            v: CORRECT_VERSION,
            ledger: location,
            kept,
            conventions: TimeConvention::new(),
            correction: CorrectionOutput::of(correction),
            already,
        }
    }

    /// The output as plain text, one labelled line each, without a final line
    /// break.
    pub(crate) fn text(&self) -> String {
        let label = if self.already {
            "correction already kept"
        } else {
            "correction kept"
        };
        [
            ledger_line(&self.ledger),
            format!("{label}: {}", self.correction.sentence()),
            format!("made at: {}", self.correction.made_at()),
        ]
        .join("\n")
    }
}
