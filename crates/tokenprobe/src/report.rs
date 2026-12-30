//! `report`: what the ledger took in and what it could not. Nothing is added up.
//!
//! What was taken in is told in counts. The inputs that could not be read are counted by why, and
//! each is named under its reason: the path it came by, its size, when it was received and the
//! digest of its bytes.

use std::collections::BTreeMap;
use std::io::{self, Write};

use tokenprobe_core::app;
use tokenprobe_core::domain::received::{Path, Paths, Unread};
use tokenprobe_core::domain::row::{CallRow, Placed, Row};

use crate::Outcome;
use crate::ledger::LedgerFile;
use crate::reader::domain::time::Timestamp;
use crate::reader::rfc3339::time_text;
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
    let mut unread: BTreeMap<&str, Vec<&Unread>> = BTreeMap::new();
    for input in sorted.book.unread() {
        unread.entry(input.why.as_str()).or_default().push(input);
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
        "labels that wait for an event or a record of their tool call or subagent: {}",
        sorted.waiting
    )?;
    writeln!(
        out,
        "inputs that could not be read: {}",
        unread.values().map(Vec::len).sum::<usize>()
    )?;
    for (why, inputs) in &unread {
        writeln!(out, "  {why}: {}", inputs.len())?;
        for input in inputs {
            let came_by = match input.path {
                Path::Record => "record",
                Path::Event => "event",
            };
            writeln!(
                out,
                "    {came_by}, {} bytes, received {}, sha256 {}",
                input.size,
                time_text(Timestamp::from_unix_nanos(input.at.0)),
                input.digest.as_str()
            )?;
        }
    }
    let passed_over = sorted.book.passed_over();
    writeln!(
        out,
        "lines of the ledger that cannot be read: {}",
        passed_over.lines
    )?;
    writeln!(
        out,
        "entries of a kind this tokenprobe does not know: {}",
        passed_over.unknown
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
