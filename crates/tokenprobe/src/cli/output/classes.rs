//! What `label` prints, and the name of the rules a document was made under
//! (REQ-22, REQ-23).
//!
//! ```text
//! RulesRef               ─RulesOutput::of──> { id, version, date, sha256 }
//! KeepOutcome<KeptLabel> ─LabelOutput::new─> { kept: wire_names::kept, conventions, label }
//! ```
//!
//! The time a label was made is a `Moment`, stated by `conventions.time`.

use serde::Serialize;
use tokenprobe::app::kept::KeepOutcome;
use tokenprobe::domain::classify::RulesRef;
use tokenprobe::domain::label::KeptLabel;
use tokenprobe::infra::rfc3339::date_text;

use super::{KeptName, Location, Moment, TimeConvention, VERSION, ledger_line};

/// What names the rules (REQ-23).
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct RulesOutput {
    id: String,
    version: String,
    date: String,
    sha256: String,
}

impl RulesOutput {
    pub(super) fn of(reference: &RulesRef) -> Self {
        Self {
            id: reference.id().as_str().to_owned(),
            version: reference.version().as_str().to_owned(),
            date: date_text(reference.date()),
            sha256: reference.digest().to_hex(),
        }
    }
}

/// A label as the ledger holds it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct LabelHeld {
    key: String,
    session: String,
    label: String,
    follows: Option<String>,
    made_at: Moment,
}

impl LabelHeld {
    fn of(kept: &KeptLabel) -> Self {
        let label = kept.label();
        Self {
            key: kept.key().to_hex(),
            session: label.session().as_str().to_owned(),
            label: label.text().as_str().to_owned(),
            follows: label.after().map(|key| key.to_hex()),
            made_at: Moment::of(label.made_at()),
        }
    }
}

/// The result of `label`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct LabelOutput {
    v: u8,
    ledger: Location,
    kept: KeptName,
    conventions: TimeConvention,
    label: LabelHeld,
}

impl LabelOutput {
    /// The output of a label that came to `outcome`.
    pub(crate) fn new(location: Location, outcome: &KeepOutcome<KeptLabel>) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            kept: KeptName(outcome.kept()),
            conventions: TimeConvention::new(),
            label: LabelHeld::of(outcome.record()),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let said = self.kept.said("label");
        [
            ledger_line(&self.ledger),
            format!(
                "{said}: the session {} is labelled {}",
                self.label.session, self.label.label
            ),
            format!("made at: {}", self.label.made_at),
        ]
        .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tokenprobe::app::kept::Kept;
    use tokenprobe::domain::ids::SessionId;
    use tokenprobe::domain::label::{LabelKey, LabelText, SessionLabel};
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

    fn kept_label() -> KeptLabel {
        KeptLabel::new(
            LabelKey::from_sha256(&[1; 32]),
            SessionLabel::new(
                SessionId::try_from("s1").expect("a session id"),
                None,
                LabelText::try_from("feature").expect("a label text"),
                Timestamp::from_unix_nanos(3),
            ),
        )
    }

    /// The outcome of a label kept new: the one place this module builds it.
    fn kept_new(kept: KeptLabel) -> KeepOutcome<KeptLabel> {
        KeepOutcome::of(Kept::New, kept)
    }

    /// The outcome of a label kept already by another command: the one place
    /// this module builds it.
    fn kept_already(kept: KeptLabel) -> KeepOutcome<KeptLabel> {
        KeepOutcome::of(Kept::Already, kept)
    }

    fn document(kept: &str) -> String {
        format!(
            concat!(
                r#"{{"v":1,"ledger":{{"path":"/tmp/ledger","from":"argument"}},"kept":"{kept}","#,
                r#""conventions":{{"time":"{time}"}},"#,
                r#""label":{{"key":"{key}","session":"s1","label":"feature","follows":null,"#,
                r#""made_at":"1970-01-01T00:00:00.000000003Z"}}}}"#,
            ),
            kept = kept,
            time = TIME,
            key = "01".repeat(32),
        )
    }

    #[test]
    fn a_label_new_or_already_kept_is_written_and_said_so() {
        let kept = LabelOutput::new(location(), &kept_new(kept_label()));
        assert_eq!(
            serde_json::to_string(&kept).expect("serializes"),
            document("new")
        );
        assert_eq!(
            kept.text(),
            [
                "ledger: /tmp/ledger (from argument)",
                "label kept: the session s1 is labelled feature",
                "made at: 1970-01-01T00:00:00.000000003Z",
            ]
            .join("\n")
        );

        let already = LabelOutput::new(location(), &kept_already(kept_label()));
        assert_eq!(
            serde_json::to_string(&already).expect("serializes"),
            document("already")
        );
        assert_eq!(
            already.text(),
            [
                "ledger: /tmp/ledger (from argument)",
                "label already kept: the session s1 is labelled feature",
                "made at: 1970-01-01T00:00:00.000000003Z",
            ]
            .join("\n")
        );
    }
}
