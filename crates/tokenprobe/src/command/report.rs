//! `report`: what the ledger took in and what it could not. Nothing is added up.
//!
//! What was taken in is told in counts, of the rows as they are made. The inputs that could not be
//! read are counted by why, and each is named under its reason: the path it came by, its size, when
//! it was received and the digest of its bytes. One that an import read since is not among them.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::Path;

use crate::adapters::claude_code::time::time_text;
use tokenprobe_core::app;
use tokenprobe_core::domain::call::{Paths, Unread};
use tokenprobe_core::domain::row::{AskedBy, Desk, Placed, Row, Unwritten};
use tokenprobe_core::ports::{End, OutputFailed, RowOutput, Unended};

use super::Whole;
use crate::Outcome;
use crate::view::rows::unlabelled;

pub fn run(ledger: &Path) -> Outcome<()> {
    let whole = Whole::of(ledger)?;
    let inputs = app::rows::unread(&whole.calls)?;
    let mut unread: BTreeMap<&str, Vec<&Unread>> = BTreeMap::new();
    for input in &inputs {
        unread.entry(input.why.as_str()).or_default().push(input);
    }
    let mut counts = Counts::default();
    let end = whole.write(&mut counts)?;

    let mut out = io::stdout().lock();
    writeln!(out, "sessions: {}", counts.sessions.len())?;
    writeln!(out, "calls: {}", end.calls)?;
    writeln!(
        out,
        "  from the events and the records: {}",
        counts.from_both
    )?;
    writeln!(out, "  from the events alone: {}", counts.from_events)?;
    writeln!(out, "  from the records alone: {}", counts.from_records)?;
    writeln!(
        out,
        "  on which what was received differs: {}",
        counts.differ
    )?;
    writeln!(out, "tool calls: {}", end.tool_calls)?;
    writeln!(
        out,
        "calls without an account: {}",
        counts.without.values().sum::<u64>()
    )?;
    for (why, count) in &counts.without {
        writeln!(out, "  {why}: {count}")?;
    }
    writeln!(
        out,
        "labels that wait for an event or a record of what they are on: {}",
        end.labels_waiting
    )?;
    writeln!(out, "inputs that could not be read: {}", inputs.len())?;
    for (why, inputs) in &unread {
        writeln!(out, "  {why}: {}", inputs.len())?;
        for input in inputs {
            writeln!(
                out,
                "    {}, {} bytes, received {}, sha256 {}",
                input.path.word(),
                input.size,
                time_text(input.at),
                input.digest.as_str()
            )?;
        }
    }
    let passed_over = whole.passed_over();
    writeln!(
        out,
        "lines of the ledger that cannot be read: {}",
        passed_over.lines
    )?;
    for (line, why) in &whole.damaged {
        writeln!(out, "  line {line}: {why}")?;
    }
    writeln!(
        out,
        "entries of a kind this tokenprobe does not know: {}",
        passed_over.unknown
    )?;
    Ok(())
}

/// The rows, counted and let go.
#[derive(Default)]
struct Counts {
    /// Those of the rows: that of each, and those a call was copied into.
    sessions: BTreeSet<String>,
    from_both: u64,
    from_events: u64,
    from_records: u64,
    differ: u64,
    /// The calls without an account, by why.
    without: BTreeMap<&'static str, u64>,
}

impl RowOutput for Counts {
    fn begin(&mut self, _: &Desk) -> Result<Unended, OutputFailed> {
        Ok(Unended::begun())
    }

    fn row(&mut self, row: Unwritten) -> Result<(), OutputFailed> {
        let row = match row.write() {
            Row::Call(row) => row,
            Row::ToolCall(row) => {
                let session = match &row.asked_by {
                    AskedBy::Call { whole, .. } => Some(&whole.session),
                    AskedBy::Run { asked, .. } => Some(&asked.session),
                    // The conversation it names can be that of a subagent: none is counted.
                    AskedBy::Unplaced { .. } | AskedBy::Unknown => None,
                };
                self.sessions.extend(session.map(ToString::to_string));
                return Ok(());
            }
        };
        self.sessions.insert(row.whole.session.to_string());
        let copied = row.whole.copied_in.iter().map(ToString::to_string);
        self.sessions.extend(copied);
        match row.whole.paths {
            Paths::Both => self.from_both += 1,
            Paths::EventsAlone => self.from_events += 1,
            Paths::RecordsAlone => self.from_records += 1,
        }
        self.differ += u64::from(!row.whole.differences.is_empty());
        if let Placed::Unlabelled(why) = &row.marks.placed {
            *self.without.entry(unlabelled(why)).or_default() += 1;
        }
        Ok(())
    }

    fn end(&mut self, begun: Unended, _: End) -> Result<(), OutputFailed> {
        begun.end();
        Ok(())
    }
}
