//! `export`: writes the calls of the ledger as JSON lines for another tool to
//! read (REQ-39, ADR-50, ADR-52).
//!
//! ```text
//! --prices FILE ─> Pricing    (read before the ledger is opened, by `files::read`;
//!                              without it: no table)
//! Ledger::read_calls(scope) ─> ReadCalls { calls, damaged }
//!
//! --format json
//!   Ledger::place_facts() ─> PlaceFacts (submissions, stamps, records of runs,
//!                                        work placements; no marks, no
//!                                        declarations; no commit named:
//!                                        a commit's placement file that
//!                                        cannot be read is counted only,
//!                                        ADR-114)
//!   ExportHeader (Pricing, the rule that located the ledger)        ─┐
//!   for each call, in the order of Calls::iter:                      ├─> out, a line each
//!       Pricing::price(call), PlaceFacts::place_of(call)             │
//!         ─> ExportCall::of                                          │
//!   ExportEnd (Calls::len, the damaged files,                        │
//!              the files a place is decided from not read)          ─┘
//!   damaged files ─> a notice on standard error as well
//!   files a place is decided from not read ─> a notice of their own
//!
//! --format otel-genai
//!   otel_genai::export(&Calls, &Pricing) ─> GenAiExport ─┬─ lines() ─> out, a line each
//!                                                        ├─ without_time() ─> Finished::notices
//!                                                        └─ damaged files ──> Finished::notices
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It writes to the writer `main` handed to [`super::run`], as the rules of
//!   [`super`] allow, and flushes it before it returns.
//! - It decides nothing about a call. What a table made of a call, why a value
//!   is absent and what was found about the call are the core's values
//!   ([`tokenprobe::domain::price::Pricing::price`], `Measured`, `Findings`),
//!   and the lines only write them. For `otel-genai` it decides still less: the
//!   core makes the spans and says how many calls it left out
//!   ([`tokenprobe::infra::otel_genai`]), and this module writes the spans and
//!   puts the count in a notice.
//! - The calls are written in the order of [`tokenprobe::domain::call::Calls::iter`],
//!   and the last line of the `json` form holds `Calls::len`.
//! - The `work` of a line of the `json` form is the place
//!   [`tokenprobe::domain::place::PlaceFacts::place_of`] says, read from the
//!   submissions, the stamps, the records of runs and the work placements of
//!   the whole ledger, whatever `--session` says; the work marks and the work
//!   declarations are not read. `otel-genai`
//!   writes no work: it keeps the form OTLP gives it.
//!
//! What the lines promise a reader, the order and the last line included, is
//! the "`export`" part of the crate doc.
//!
//! # Errors
//!
//! Those of `report` ([`super::error`]), `GenAi` for `otel-genai`, and `Write`:
//! a line could not be written; look at where the standard output goes. For
//! `json`, `PlaceFacts` too: the calls of the whole ledger, the prompt
//! submissions, the prompt stamps, the records of runs or the work placements
//! could not be listed ([`tokenprobe::app::ports::StoreError`]).
//! A file of them that cannot be read is not an error: it is named in the end
//! line's `place_damaged_files` and in a notice.

use std::io::Write;

use serde::Serialize;
use tokenprobe::domain::call::Call;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::price::{CallCost, Pricing};
use tokenprobe::domain::totals::TotalsError;
use tokenprobe::infra::ledger::Ledger;
use tokenprobe::infra::otel_genai;

use super::location::Source;
use super::output::{ExportCall, ExportEnd, ExportHeader};
use super::{CliError, Finished, scope};

/// Writes the calls of `session` (or of all sessions) in `ledger` to `out`,
/// priced as `pricing` says, which was made from the table read before the
/// ledger was opened.
///
/// `from` is the rule that decided where the ledger is; the ledger's path is
/// not part of the output.
pub(super) fn run(
    out: &mut dyn Write,
    ledger: &Ledger,
    from: Source,
    session: Option<&SessionId>,
    pricing: &Pricing<'_>,
) -> Result<Finished, CliError> {
    let read = ledger
        .read_calls(&scope(session))
        .map_err(CliError::Calls)?;
    let calls = read.calls();
    // The submissions, the stamps, the records of runs and the work placements
    // of the whole ledger: a call finds the stamp of the prompt its place
    // reaches in its own session, and the placements that hold over it. The
    // work marks and the work declarations are not read.
    let facts = ledger.place_facts().map_err(CliError::PlaceFacts)?;

    write_line(out, &ExportHeader::new(from, session, pricing))?;
    for call in calls.iter() {
        let cost = priced(pricing, call)?;
        write_line(out, &ExportCall::of(call, &cost, &facts.place_of(call))?)?;
    }
    // A count of calls in memory fits a `u64`; the saturation only keeps the
    // conversion total.
    let number = u64::try_from(calls.len()).unwrap_or(u64::MAX);
    write_line(
        out,
        &ExportEnd::new(number, read.damaged(), facts.damaged()),
    )?;
    out.flush().map_err(CliError::Write)?;
    let mut finished = Finished::done(String::new());
    finished
        .notices
        .extend(damaged_notice(read.damaged().count()));
    finished
        .notices
        .extend(place_damaged_notice(facts.damaged().count()));
    Ok(finished)
}

/// What `pricing` made of `call`: the cost a line of an export, and a line of the
/// sorted entries ([`super::sorted`]), writes.
pub(super) fn priced<'a>(pricing: &Pricing<'a>, call: &Call) -> Result<CallCost<'a>, CliError> {
    pricing
        .price(call)
        .map_err(|error| CliError::Totals(TotalsError::ComputedCost(error)))
}

/// Writes the calls of `session` (or of all sessions) in `ledger` to `out` as
/// the spans of the OpenTelemetry GenAI conventions, one line each, priced as
/// `pricing` says.
///
/// The calls the core left out for having no time are one notice, and the files
/// of the ledger that could not be read another, which `main` writes to
/// standard error; they do not change the exit code.
pub(super) fn run_otel_genai(
    out: &mut dyn Write,
    ledger: &Ledger,
    session: Option<&SessionId>,
    pricing: &Pricing<'_>,
) -> Result<Finished, CliError> {
    let read = ledger
        .read_calls(&scope(session))
        .map_err(CliError::Calls)?;
    // The plan is made whole before a line is written, so a call that cannot be
    // converted leaves the output empty.
    let export = otel_genai::export(read.calls(), pricing).map_err(CliError::GenAi)?;
    for line in export.lines() {
        write_line(out, &line)?;
    }
    out.flush().map_err(CliError::Write)?;
    let mut finished = Finished::done(String::new());
    let without_time = export.without_time();
    if without_time > 0 {
        finished.notices.push(without_time_notice(without_time));
    }
    // The spans have no line to carry it, so the damaged files are a notice.
    finished
        .notices
        .extend(damaged_notice(read.damaged().count()));
    Ok(finished)
}

/// The sentence that says how many files of the ledger could not be read, so
/// that the calls they held are not in the output; none when none is damaged.
/// It says "the output", and not "the export", because `classes --sorted` and
/// `outcomes --sorted` say it the same way ([`super::sorted`]) and write lines
/// that are not an export.
pub(super) fn damaged_notice(number: u64) -> Option<String> {
    match number {
        0 => None,
        1 => Some(
            "1 file of the ledger could not be read, and what it held is not in the output; \
             report names it"
                .to_owned(),
        ),
        number => Some(format!(
            "{number} files of the ledger could not be read, and what they held is not in \
             the output; report names them"
        )),
    }
}

/// The sentence that says how many files of the ledger a place is decided from
/// could not be read (`place_damaged_files`: the prompt and stamp files, the
/// files of the records a subagent's route reads (ADR-109), the work
/// placement files (ADR-110) and the work mark files, since whether one of
/// tokenprobe's tools made a mark cannot be read (ADR-112)), and what that
/// does to the work of the calls;
/// none when none is damaged. A call whose route needs a fact such a file held
/// is written outside any work, under the reason of that fact: `stamp_missing`
/// or `submission_not_seen` for a stamp, the reason of a record not seen for a
/// record of a route, `placement_broken` for a placement. A prompt file that
/// cannot be read changes only a prompt with no readable stamp (the core's
/// `PlaceFacts::place_of_prompt` reads the stamp first). It is apart from
/// [`damaged_notice`]: these calls are in the output. `classes --sorted` and
/// `outcomes --sorted` say it the same way ([`super::sorted`]).
pub(super) fn place_damaged_notice(number: u64) -> Option<String> {
    match number {
        0 => None,
        1 => Some(
            "1 file of the ledger a place is decided from could not be read: a call whose \
             route needs what it held is written outside any work, under the reason of what \
             is missing (stamp_missing or submission_not_seen for a stamp, a record not \
             seen for a record of a route, placement_broken for a placement); \
             report --by work names it"
                .to_owned(),
        ),
        number => Some(format!(
            "{number} files of the ledger a place is decided from could not be read: a call \
             whose route needs what one of them held is written outside any work, under the \
             reason of what is missing (stamp_missing or submission_not_seen for a stamp, a \
             record not seen for a record of a route, placement_broken for a placement); \
             report --by work names them"
        )),
    }
}

/// The sentence that says how many calls were not written as spans, and where
/// they are.
fn without_time_notice(number: u64) -> String {
    if number == 1 {
        "1 call has no time and was not exported as a span; export --format json carries it"
            .to_owned()
    } else {
        format!(
            "{number} calls have no time and were not exported as spans; export --format json carries them"
        )
    }
}

/// Writes `line` as one line of JSON, with its line break. The lines of the
/// sorted entries are written by it too ([`super::sorted`]).
pub(super) fn write_line<T: Serialize>(out: &mut dyn Write, line: &T) -> Result<(), CliError> {
    let mut text = serde_json::to_string(line).map_err(CliError::Json)?;
    text.push('\n');
    out.write_all(text.as_bytes()).map_err(CliError::Write)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_of_the_files_a_place_is_decided_from_is_its_own_and_none_for_none() {
        assert_eq!(place_damaged_notice(0), None);
        assert_eq!(
            place_damaged_notice(2).as_deref(),
            Some(
                "2 files of the ledger a place is decided from could not be read: a call \
                 whose route needs what one of them held is written outside any work, under \
                 the reason of what is missing (stamp_missing or submission_not_seen for a \
                 stamp, a record not seen for a record of a route, placement_broken for a \
                 placement); report --by work names them"
            )
        );
        assert_ne!(place_damaged_notice(1), damaged_notice(1));
    }

    #[test]
    fn the_notice_says_how_many_calls_were_left_out_and_where_they_are() {
        assert_eq!(
            without_time_notice(2),
            "2 calls have no time and were not exported as spans; export --format json carries them"
        );
        assert_eq!(
            without_time_notice(1),
            "1 call has no time and was not exported as a span; export --format json carries it"
        );
    }
}
