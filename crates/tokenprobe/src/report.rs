//! `report`: what the ledger took in and what it could not, in counts. Nothing is added up.

use std::collections::BTreeMap;
use std::io::{self, Write};

use tokenprobe_core::app;
use tokenprobe_core::domain::received::Paths;
use tokenprobe_core::domain::row::{CallRow, Placed, Row};

use crate::Outcome;
use crate::ledger::LedgerFile;
use crate::view::unlabelled;

pub fn run(ledger: &LedgerFile) -> Outcome<()> {
    let sorted = app::sorted(ledger)?;
    let calls: Vec<&CallRow> = sorted
        .rows
        .iter()
        .filter_map(|row| match row {
            Row::Call(row) => Some(row),
            Row::ToolCall(_) => None,
        })
        .collect();
    let by = |paths: Paths| calls.iter().filter(|row| row.whole.paths == paths).count();
    let differ = calls
        .iter()
        .filter(|row| !row.whole.differences.is_empty())
        .count();
    let mut without: BTreeMap<&str, usize> = BTreeMap::new();
    for row in &calls {
        if let Placed::Unlabelled(why) = &row.marks.placed {
            *without.entry(unlabelled(why)).or_default() += 1;
        }
    }
    let mut unread: BTreeMap<&str, usize> = BTreeMap::new();
    for input in sorted.book.unread() {
        *unread.entry(input.why.as_str()).or_default() += 1;
    }

    let mut out = io::stdout().lock();
    writeln!(out, "sessions: {}", sorted.book.sessions().count())?;
    writeln!(out, "calls: {}", calls.len())?;
    writeln!(
        out,
        "  from the events and the records: {}",
        by(Paths::Both)
    )?;
    writeln!(out, "  from the events alone: {}", by(Paths::EventsAlone))?;
    writeln!(out, "  from the records alone: {}", by(Paths::RecordsAlone))?;
    writeln!(out, "  on which what was received differs: {differ}")?;
    writeln!(out, "tool calls: {}", sorted.rows.len() - calls.len())?;
    writeln!(
        out,
        "calls without an account: {}",
        without.values().sum::<usize>()
    )?;
    for (why, count) in &without {
        writeln!(out, "  {why}: {count}")?;
    }
    writeln!(
        out,
        "labels that wait for the record of their tool call or subagent: {}",
        sorted.waiting
    )?;
    writeln!(
        out,
        "inputs that could not be read: {}",
        unread.values().sum::<usize>()
    )?;
    for (why, count) in &unread {
        writeln!(out, "  {why}: {count}")?;
    }
    let passed_over = sorted.book.passed_over();
    writeln!(
        out,
        "lines of the ledger that cannot be read: {}",
        passed_over.lines
    )?;
    writeln!(
        out,
        "entries passed over, for what they rest on is not there: {}",
        passed_over.entries.len()
    )?;
    for why in &passed_over.entries {
        writeln!(out, "  {why}")?;
    }
    Ok(())
}
