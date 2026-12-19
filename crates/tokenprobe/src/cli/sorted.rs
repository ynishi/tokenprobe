//! `classes --sorted` and `outcomes --sorted`: writes the calls as they were
//! sorted, one JSON line each, for another tool to read (REQ-22, REQ-23,
//! REQ-26, REQ-35, REQ-39; ADR-88).
//!
//! ```text
//! Ledger::place_facts() ─> PlaceFacts (submissions, stamps, records of runs,
//!                          work placements; no marks, no declarations; no
//!                          commit named: classes, and outcomes of unit `run`)
//! ReadClassedOutcomes::work_facts().placed() ─> PlaceFacts (outcomes of unit
//!                          `work`: read once by the judgement; ADR-114)
//! classes:  ReadClasses ─ account, PlaceFacts ─> SortedEntries::of
//! outcomes: ReadClassedOutcomes ─ classed, PlaceFacts ─> SortedEntries::of_outcomes
//!           under the unit `work`: ReadClassedOutcomes::work(pricing)
//!             ─> WorkOutcomes::slot_of_call ─> each line's work_outcome
//!                (the part, with the tie the judgement read)
//!
//!   SortedHeader (the rule that located the ledger, the rules, what the kinds
//!                 were read with, the definition for outcomes, the pricing)  ─┐
//!   for each entry, in the order of Calls::iter:                               ├─> out, a line each
//!       Pricing::price(call) ─> SortedEntryLine::of_classes | of_outcomes     │
//!   SortedEnd (ExactSizeIterator::len, what could not be read,                │
//!              the files a place is decided from not read)                   ─┘
//!   damaged files ─> a notice on standard error as well
//!   files a place is decided from not read ─> a notice of their own
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It writes to the writer `main` handed to [`super::run`], as `export` does,
//!   and flushes it before it returns. The global `--json` changes nothing: the
//!   output is always JSON lines.
//! - It decides nothing: the entries, in their order, with the place of each on
//!   each axis, the kind of its run, and what the pricing made of its call, and
//!   for `outcomes` the outcome part of its run and the commits counted as
//!   linked to it, are the core's values
//!   ([`tokenprobe::domain::sorted::SortedEntries`],
//!   [`tokenprobe::domain::price::Pricing::price`]). They are made from the same
//!   map the totals of the same command are made from, so the lines add up to
//!   what `classes` and `outcomes` print. The number on the end line is the
//!   count the core's entries give, never one made here.
//! - The rules and the definition the entries were made under are read, and the
//!   ledger is read once, by the commands that call this
//!   ([`super::classes`], [`super::outcomes`]).
//!
//! What the lines promise a reader is the "`--sorted`" part of the crate doc.
//!
//! # Errors
//!
//! Those of `classes` and `outcomes` ([`super::error`]), `PlaceFacts` when the
//! calls of the whole ledger, the prompt submissions, the prompt stamps, the
//! records of runs or the work placements could not be listed
//! ([`tokenprobe::app::ports::StoreError`]; a file of them that cannot be read
//! is not an error, but `place_damaged_files` and a notice), `Totals` for a sum or a
//! computed cost that does not fit, and `Write`: a line could not be written;
//! look at where the standard output goes. A line is written as soon as it is
//! made, so an error that comes after the first line leaves a document without
//! its end line, which tells the reader it was cut.

use std::io::Write;

use tokenprobe::app::classed_outcomes::ReadClassedOutcomes;
use tokenprobe::app::classes::ReadClasses;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::place::PlaceFacts;
use tokenprobe::domain::price::Pricing;
use tokenprobe::domain::sorted::SortedEntries;
use tokenprobe::domain::uncounted::Damaged;
use tokenprobe::infra::ledger::Ledger;

use super::export::{damaged_notice, place_damaged_notice, priced, write_line};
use super::location::Source;
use super::output::{DefinitionHeader, SortedEnd, SortedEntryLine, SortedHeader, Unreadable};
use super::{CliError, Finished};

/// Writes the entries of what `classes` read to `out`: one line for each call,
/// between a header and an end line.
///
/// `from` is the rule that decided where the ledger is; the ledger's path is
/// not part of the output.
pub(super) fn run_classes(
    out: &mut dyn Write,
    ledger: &Ledger,
    read: &ReadClasses,
    from: Source,
    session: Option<&SessionId>,
    pricing: &Pricing<'_>,
    unreadable: Unreadable<'_>,
) -> Result<Finished, CliError> {
    let account = read.account();
    let facts = ledger.place_facts().map_err(CliError::PlaceFacts)?;
    let rules = account.rules();
    let entries = SortedEntries::of(account, &facts);
    let count = entries.len();
    let header = SortedHeader::of_classes(from, session, rules, read.kind_sources(), pricing);
    write_line(out, &header)?;
    for entry in entries {
        let cost = priced(pricing, entry.call())?;
        write_line(out, &SortedEntryLine::of_classes(&entry, rules, &cost)?)?;
    }
    finish(out, count, unreadable, facts.damaged())
}

/// Writes the entries of what `outcomes` read with rules to `out`: one line for
/// each call of the range, with the outcome part of its run and the commits
/// counted as linked to it, between a header that names the definition and an
/// end line.
///
/// `github` is the repository `--github` was given, which the header repeats.
#[expect(
    clippy::too_many_arguments,
    reason = "the ledger, what was read and what the header and end line repeat; grouping them would only move the list"
)]
pub(super) fn run_outcomes(
    out: &mut dyn Write,
    ledger: &Ledger,
    read: &ReadClassedOutcomes,
    from: Source,
    session: Option<&SessionId>,
    github: Option<&str>,
    pricing: &Pricing<'_>,
    unreadable: Unreadable<'_>,
) -> Result<Finished, CliError> {
    let classed = read.classed();
    // Under the unit `work`, the place facts the judgement read once, before
    // the commits were judged (ADR-114); under the unit `run`, which places no
    // commit, the ledger's, naming no commit.
    let read_here: PlaceFacts;
    let facts: &PlaceFacts = match read.work_facts() {
        Some(work) => work.placed(),
        None => {
            read_here = ledger.place_facts().map_err(CliError::PlaceFacts)?;
            &read_here
        }
    };
    let rules = classed.rules();
    // Under the unit `work`, what came of the piece of work of each call, from
    // the same place facts the lines' `work` is written from (ADR-111).
    let by_work = read.work(pricing)?;
    let entries = SortedEntries::of_outcomes(classed, facts);
    let count = entries.len();
    let definition = DefinitionHeader::of(classed.outcomes(), github);
    let header = SortedHeader::of_outcomes(
        from,
        session,
        rules,
        read.kind_sources(),
        definition,
        pricing,
    );
    write_line(out, &header)?;
    for entry in entries {
        let cost = priced(pricing, entry.call())?;
        let work = by_work
            .as_ref()
            .map(|outcomes| outcomes.slot_of_call(entry.call()));
        write_line(
            out,
            &SortedEntryLine::of_outcomes(&entry, rules, work, &cost)?,
        )?;
    }
    finish(out, count, unreadable, facts.damaged())
}

/// Writes the end line, which counts the `entries` written and says what could
/// not be read, flushes `out`, and gives the notice of the damaged files and
/// that of the files a place is decided from that could not be read
/// (`place_damaged`: the prompt, stamp, record, placement and work mark
/// files).
fn finish(
    out: &mut dyn Write,
    entries: usize,
    unreadable: Unreadable<'_>,
    place_damaged: &Damaged,
) -> Result<Finished, CliError> {
    // A count of entries in memory fits a `u64`; the saturation only keeps the
    // conversion total.
    let number = u64::try_from(entries).unwrap_or(u64::MAX);
    write_line(out, &SortedEnd::new(number, unreadable, place_damaged))?;
    out.flush().map_err(CliError::Write)?;
    let mut finished = Finished::done(String::new());
    finished
        .notices
        .extend(damaged_notice(unreadable.damaged.count()));
    finished
        .notices
        .extend(place_damaged_notice(place_damaged.count()));
    Ok(finished)
}
