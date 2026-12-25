//! `classes --sorted`: writes the calls as they were sorted, one JSON line each,
//! for another tool to read (REQ-23, REQ-35, REQ-39, REQ-50, REQ-51, REQ-56;
//! ADR-134, ADR-147).
//!
//! ```text
//! Ledger::place_facts() ─> PlaceFacts (submissions, stamps, records of runs,
//!                          work placements; no declarations; no commit named)
//! ReadClasses ─ account, PlaceFacts ─> SortedEntries::of
//!
//!   SortedHeader (the rule that located the ledger, the rules, the chart, what
//!                 the kinds were read with)                                 ─┐
//!   for each entry, in the order of Calls::iter: SortedEntryLine::of         ├─> out, a line each
//!   SortedEnd (ExactSizeIterator::len, what could not be read,               │
//!              the files a place is decided from not read)                  ─┘
//!   damaged files ─> a notice on standard error as well
//!   files a place is decided from not read ─> a notice of their own
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It writes to the writer `main` handed to [`super::run`], as `export` does,
//!   and flushes it before it returns. The global `--json` changes nothing: the
//!   output is always JSON lines.
//! - It decides nothing: the entries, in their order, with the account and the
//!   piece of work of each, are the core's values
//!   ([`tokenprobe::domain::sorted::SortedEntries`]), and the number on the end
//!   line is the count they give. Nothing is added up.
//! - The rules are read, and the calls are read once, by [`super::classes`].
//!
//! What the lines promise a reader is the "`--sorted`" part of the crate doc.
//!
//! # Errors
//!
//! Those of `classes` ([`super::error`]), `PlaceFacts` when the calls of the
//! whole ledger, the prompt submissions, the prompt stamps, the records of runs
//! or the work placements could not be listed
//! ([`tokenprobe::app::ports::StoreError`]; a file of them that cannot be read
//! is not an error, but `place_damaged_files` and a notice), and `Write`: a line
//! could not be written; look at where the standard output goes. A line is
//! written as soon as it is made, so an error that comes after the first line
//! leaves a document without its end line, which tells the reader it was cut.

use std::io::Write;

use tokenprobe::app::classes::ReadClasses;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::sorted::SortedEntries;
use tokenprobe::infra::ledger::Ledger;

use super::export::{IN_END_LINE, damaged_notice, place_damaged_notice, write_line};
use super::location::Source;
use super::output::{SortedEnd, SortedEntryLine, SortedHeader, Unreadable};
use super::{CliError, Finished};

/// Writes the entries of what `classes` read to `out`: one line for each call,
/// between a header and an end line.
///
/// `from` is the rule that decided where the ledger is; the ledger's path is
/// not part of the output.
pub(super) fn run(
    out: &mut dyn Write,
    ledger: &Ledger,
    read: &ReadClasses,
    from: Source,
    session: Option<&SessionId>,
    unreadable: Unreadable<'_>,
) -> Result<Finished, CliError> {
    let account = read.account();
    let facts = ledger.place_facts().map_err(CliError::PlaceFacts)?;
    let rules = account.rules();
    let entries = SortedEntries::of(account, &facts);
    // A count of entries in memory fits a `u64`; the saturation only keeps the
    // conversion total.
    let number = u64::try_from(entries.len()).unwrap_or(u64::MAX);
    write_line(
        out,
        &SortedHeader::new(from, session, rules, read.kind_sources()),
    )?;
    for entry in entries {
        write_line(out, &SortedEntryLine::of(&entry, rules.chart()))?;
    }
    write_line(out, &SortedEnd::new(number, unreadable, facts.damaged()))?;
    out.flush().map_err(CliError::Write)?;
    let mut finished = Finished::done(String::new());
    finished
        .notices
        .extend(damaged_notice(unreadable.damaged.count(), IN_END_LINE));
    finished
        .notices
        .extend(place_damaged_notice(facts.damaged().count()));
    Ok(finished)
}
