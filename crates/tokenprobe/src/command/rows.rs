//! `rows`: a JSON line for each call and each tool call, as they are made.

use std::io::{self, BufWriter, StdoutLock, Write};
use std::path::Path;

use tokenprobe_core::domain::row::{Desk, Unwritten};
use tokenprobe_core::ports::{End, OutputFailed, RowOutput, Unended};

use super::Whole;
use crate::Outcome;
use crate::view::rows::{self, PassedOver};

pub fn run(ledger: &Path) -> Outcome<()> {
    let whole = Whole::of(ledger)?;
    let mut lines = Lines {
        passed_over: whole.passed_over(),
        out: BufWriter::new(io::stdout().lock()),
    };
    whole.write(&mut lines)?;
    Ok(())
}

/// Where the rows go: standard output, with the line that explains them and the one that ends them.
struct Lines<'a> {
    passed_over: PassedOver,
    out: BufWriter<StdoutLock<'a>>,
}

impl RowOutput for Lines<'_> {
    fn begin(&mut self, desk: &Desk) -> Result<Unended, OutputFailed> {
        let header = rows::header(desk.reading.used(), &desk.prices);
        writeln!(self.out, "{header}").map_err(failed)?;
        Ok(Unended::begun())
    }

    fn row(&mut self, row: Unwritten) -> Result<(), OutputFailed> {
        writeln!(self.out, "{}", rows::row(&row.write())).map_err(failed)
    }

    fn end(&mut self, begun: Unended, end: End) -> Result<(), OutputFailed> {
        writeln!(self.out, "{}", rows::end(&end, &self.passed_over)).map_err(failed)?;
        self.out.flush().map_err(failed)?;
        begun.end();
        Ok(())
    }
}

/// Why a line was not written.
pub fn failed(why: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> OutputFailed {
    OutputFailed(why.into())
}
