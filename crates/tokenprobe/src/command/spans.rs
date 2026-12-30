//! `spans`: a span of the OpenTelemetry GenAI conventions for each call, as the rows are made.

use std::io::{self, BufWriter, StdoutLock, Write};
use std::path::Path;

use tokenprobe_core::domain::row::{Desk, Row, Unwritten};
use tokenprobe_core::ports::{End, OutputFailed, RowOutput, Unended};

use super::Whole;
use super::rows::failed;
use crate::view::spans::Spans;
use crate::{Outcome, system};

pub fn run(ledger: &Path, destination: Option<&str>) -> Outcome<()> {
    let spans = Spans::of(system::settings()?.destination(destination)?.handed)?;
    let whole = Whole::of(ledger)?;
    let mut lines = Lines {
        spans,
        out: BufWriter::new(io::stdout().lock()),
        without_time: 0,
    };
    whole.write(&mut lines)?;
    if lines.without_time > 0 {
        let count = lines.without_time;
        eprintln!("tokenprobe: calls that have no time and are no span: {count}");
    }
    Ok(())
}

/// Where the spans go: standard output.
struct Lines<'a> {
    spans: Spans,
    out: BufWriter<StdoutLock<'a>>,
    without_time: u64,
}

impl RowOutput for Lines<'_> {
    fn begin(&mut self, _: &Desk) -> Result<Unended, OutputFailed> {
        Ok(Unended::begun())
    }

    fn row(&mut self, row: Unwritten) -> Result<(), OutputFailed> {
        let row = match row.write() {
            Row::Call(row) => row,
            Row::ToolCall(_) => return Ok(()),
        };
        match self.spans.line(&row).map_err(failed)? {
            Some(line) => writeln!(self.out, "{line}").map_err(failed)?,
            None => self.without_time += 1,
        }
        Ok(())
    }

    fn end(&mut self, begun: Unended, _: End) -> Result<(), OutputFailed> {
        self.out.flush().map_err(failed)?;
        begun.end();
        Ok(())
    }
}
