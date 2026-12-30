//! `fields`: what would be handed over, to look at before it is.

use std::io::{self, Write};

use crate::settings::Destination;
use crate::view::handed::Field;
use crate::{Outcome, system};

pub fn run(destination: Option<&str>) -> Outcome<()> {
    let Destination { handed, says } = system::settings()?.destination(destination)?;
    let mut out = io::stdout().lock();
    writeln!(out, "{:<7} {:<14} what it is", "handed", "field")?;
    for field in Field::ALL {
        let is_handed = if handed.hands(*field) { "yes" } else { "no" };
        writeln!(out, "{is_handed:<7} {:<14} {}", field.name(), field.what())?;
    }
    writeln!(out, "\n{}", says)?;
    Ok(())
}
