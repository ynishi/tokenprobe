//! What `correct` prints: [`CorrectOutput`], as JSON and as text (REQ-14,
//! REQ-27; ADR-38, ADR-78).
//!
//! ```text
//! KeepOutcome<KeptCorrection> ──CorrectOutput::new──> CorrectOutput ──┬─ serde_json ──> one JSON document
//!   kept(): Kept                 "kept": wire_names::kept                └─ text()      ──> labelled lines
//!   record(): the correction as the ledger holds it, written as `links` writes a
//!             correction (`CorrectionOutput`)
//! ```
//!
//! What this module adds to the rules of [`super`]: it decides nothing. Which
//! of the two the outcome was is the core's, and the correction is written as
//! the core says it, with the key and the time the ledger holds, which for an
//! `already` is those of the correction that was kept first. The time is a
//! `Moment`, stated by `conventions.time`.

use serde::Serialize;
use tokenprobe::app::kept::KeepOutcome;
use tokenprobe::domain::link::correction::KeptCorrection;

use super::links::CorrectionOutput;
use super::{KeptName, Location, TimeConvention, ledger_line};

/// The version of the document of `correct`: 2, since `made_at` of the
/// correction is RFC 3339 in UTC and no longer nanoseconds (ADR-92).
const CORRECT_VERSION: u8 = 2;

/// The result of `correct`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CorrectOutput {
    v: u8,
    ledger: Location,
    kept: KeptName,
    conventions: TimeConvention,
    correction: CorrectionOutput,
}

impl CorrectOutput {
    /// The output of a correction that came to `outcome`.
    pub(crate) fn new(location: Location, outcome: &KeepOutcome<KeptCorrection>) -> Self {
        Self {
            v: CORRECT_VERSION,
            ledger: location,
            kept: KeptName(outcome.kept()),
            conventions: TimeConvention::new(),
            correction: CorrectionOutput::of(outcome.record()),
        }
    }

    /// The output as plain text, one labelled line each, without a final line
    /// break.
    pub(crate) fn text(&self) -> String {
        let label = self.kept.said("correction");
        [
            ledger_line(&self.ledger),
            format!("{label}: {}", self.correction.sentence()),
            format!("made at: {}", self.correction.made_at()),
        ]
        .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tokenprobe::app::kept::Kept;
    use tokenprobe::domain::commit::{CommitHash, ObjectHash};
    use tokenprobe::domain::ids::SessionId;
    use tokenprobe::domain::link::correction::{Correction, CorrectionKey, Says};
    use tokenprobe::domain::observation::{SeenPlace, SeenRun};
    use tokenprobe::domain::time::Timestamp;

    use crate::cli::location::Source;

    use super::*;

    /// What every document says of the form of a time.
    const TIME: &str = "RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one";

    fn location() -> Location {
        Location {
            path: Path::new("/tmp/ledger").to_path_buf(),
            from: Source::Argument,
        }
    }

    fn kept_correction() -> KeptCorrection {
        let commit = CommitHash::from_object(
            ObjectHash::try_from("1".repeat(40).as_str()).expect("an object hash"),
        );
        let session = SessionId::try_from("s1").expect("a session id");
        let correction = Correction::new(
            commit,
            None,
            SeenRun::new(session, SeenPlace::Main),
            Says::NotMade,
            Timestamp::from_unix_nanos(9),
        );
        KeptCorrection::new(CorrectionKey::from_sha256(&[1; 32]), correction)
    }

    /// The outcome of a correction kept new: the one place this module builds
    /// it.
    fn kept_new(kept: KeptCorrection) -> KeepOutcome<KeptCorrection> {
        KeepOutcome::of(Kept::New, kept)
    }

    /// The outcome of a correction kept already by another command: the one
    /// place this module builds it.
    fn kept_already(kept: KeptCorrection) -> KeepOutcome<KeptCorrection> {
        KeepOutcome::of(Kept::Already, kept)
    }

    fn document(kept: &str) -> String {
        format!(
            concat!(
                r#"{{"v":2,"ledger":{{"path":"/tmp/ledger","from":"argument"}},"kept":"{kept}","#,
                r#""conventions":{{"time":"{time}"}},"#,
                r#""correction":{{"key":"{key}","after":null,"commit":"{commit}","session":"s1","#,
                r#""run":{{"kind":"main"}},"says":"not_made","#,
                r#""made_at":"1970-01-01T00:00:00.000000009Z"}}}}"#,
            ),
            kept = kept,
            time = TIME,
            key = "01".repeat(32),
            commit = "1".repeat(40),
        )
    }

    fn text(said: &str) -> String {
        [
            "ledger: /tmp/ledger (from argument)".to_owned(),
            format!(
                "{said}: the main run of session s1 did not make {}",
                "1".repeat(40)
            ),
            "made at: 1970-01-01T00:00:00.000000009Z".to_owned(),
        ]
        .join("\n")
    }

    #[test]
    fn a_correction_new_or_already_kept_is_written_and_said_so() {
        let kept = kept_correction();

        let new = CorrectOutput::new(location(), &kept_new(kept.clone()));
        assert_eq!(
            serde_json::to_string(&new).expect("serializes"),
            document("new")
        );
        assert_eq!(new.text(), text("correction kept"));

        let already = CorrectOutput::new(location(), &kept_already(kept));
        assert_eq!(
            serde_json::to_string(&already).expect("serializes"),
            document("already")
        );
        assert_eq!(already.text(), text("correction already kept"));
    }
}
