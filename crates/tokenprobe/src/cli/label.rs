//! `label`: gives a session a word for its kind of work, which the rules of
//! `classes` can read (REQ-22, REQ-23; ADR-27).
//!
//! ```text
//! --session ID LABEL
//!   SessionId::try_from, LabelText::try_from   found before the ledger is opened
//!   the directory opened to read (a directory that is not a ledger is refused
//!     and nothing is made in it), then to write
//!   Ledger::label(session, text) ─> KeepOutcome<KeptLabel> ─> LabelOutput ─> text | JSON
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: whether the ledger has a call of the session, which
//!   label this one follows and whether another command recorded one first are
//!   the core's (`Ledger::label`). Only the form of the words is checked here.
//! - A label the ledger does not accept is an error with exit code 2 and writes
//!   nothing; one it accepts, or finds already kept, is exit code 0.
//!
//! # Errors
//!
//! `Session` and `LabelText` for the words given, `Label` for what the ledger did
//! not accept or could not do before it wrote the label, and `LabelRecorded` for
//! a label that was written and could not be read back: see [`super::error`].

use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::label::LabelText;
use tokenprobe::infra::ledger::Ledger;

use super::location::Location;
use super::output::LabelOutput;
use super::{CliError, Finished, render};

/// The session and the word given, each checked by the core's constructor.
pub(super) fn words_of(session: &str, label: &str) -> Result<(SessionId, LabelText), CliError> {
    let session = SessionId::try_from(session).map_err(CliError::Session)?;
    let text = LabelText::try_from(label).map_err(CliError::LabelText)?;
    Ok((session, text))
}

/// Gives `session` the label `text` in `ledger` and writes what came of it.
pub(super) fn run(
    json: bool,
    ledger: &Ledger,
    location: Location,
    session: SessionId,
    text: LabelText,
) -> Result<Finished, CliError> {
    let outcome = ledger.label(session, text).map_err(|source| {
        // A label that was written is not told as one that was not.
        if source.was_written() {
            CliError::LabelRecorded(source)
        } else {
            CliError::Label(source)
        }
    })?;
    let output = LabelOutput::new(location, &outcome);
    render(json, &output, LabelOutput::text).map(Finished::done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_or_a_word_that_is_not_valid_is_refused_by_the_word_that_is_wrong() {
        assert!(words_of("s1", "fix").is_ok());
        assert!(matches!(words_of("", "fix"), Err(CliError::Session(_))));
        assert!(matches!(words_of("s1", ""), Err(CliError::LabelText(_))));
    }
}
