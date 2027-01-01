//! The commands, one module each: what is asked on the command line, handed to a use case of the
//! core with the repositories that one names, and what is said of it.
//!
//! `rows`, `spans` and `report` read all there is. They take in what an older ledger still has and
//! what `listen` received a moment ago, say what of it cannot be read, and get the rows one after the
//! other: none of them holds the rows.
//! `rows` and `spans` ask the settings first which fields they hand over, and write nothing where
//! those cannot be told.

pub mod chart;
pub mod fields;
pub mod group;
pub mod import;
pub mod label;
pub mod prices;
pub mod report;
pub mod rows;
pub mod rules;
pub mod spans;

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::Path;

use crate::store::{CallStore, Store};
use tokenprobe_core::app::{self, stopped::Stopped};
use tokenprobe_core::ports::{Aggregate, End, RowOutput};

use crate::view::rows::PassedOver;
use crate::{adapters, system, taking};

/// Every aggregate: each has a file, and each file passes over what it cannot read.
const ALL: [Aggregate; 7] = [
    Aggregate::Chart,
    Aggregate::Rules,
    Aggregate::Label,
    Aggregate::Call,
    Aggregate::Subagent,
    Aggregate::Price,
    Aggregate::Group,
];

/// The store of a ledger with all an older one still had, and what of that was passed over.
struct Whole {
    store: Store,
    /// Its calls: all that is asked of them here is answered from one state.
    calls: CallStore,
    /// Each line that something of was passed over on, with why.
    damaged: BTreeSet<(u64, String)>,
    /// The entries of a kind that is not known.
    unknown: u64,
}

impl Whole {
    /// Takes in what an older ledger still has and what `listen` received, and says on standard error
    /// what of it cannot be.
    fn of(ledger: &Path) -> Result<Whole, Stopped> {
        let store = system::store(ledger);
        store.migration().finish()?;
        taking::before_reading(&store);
        let mut whole = Whole {
            calls: store.calls(),
            store,
            damaged: BTreeSet::new(),
            unknown: 0,
        };
        for of in ALL {
            let passed = whole.store.passed_over(of)?;
            // That of the subagents reads every line too, and would count each a second time.
            if of == Aggregate::Call {
                whole.unknown = passed.unknown;
            }
            let damaged = passed.damaged.into_iter().map(|one| (one.line, one.why));
            whole.damaged.extend(damaged);
        }
        whole.say();
        Ok(whole)
    }

    fn passed_over(&self) -> PassedOver {
        let lines: BTreeSet<u64> = self.damaged.iter().map(|(line, _)| *line).collect();
        PassedOver {
            lines: lines.len(),
            unknown: self.unknown,
        }
    }

    /// That no one reads it is no reason to stop.
    fn say(&self) {
        let old = self.store.old().display();
        let mut err = io::stderr().lock();
        for (line, why) in &self.damaged {
            let _ = writeln!(
                err,
                "tokenprobe: line {line} of the ledger {old} cannot be read and is passed over: \
                 {why}"
            );
        }
        if self.unknown > 0 {
            let _ = writeln!(
                err,
                "tokenprobe: the ledger {old} holds entries of a kind this tokenprobe does not \
                 know ({}), which a newer one wrote; they are passed over. \
                 `cargo install --locked tokenprobe` installs the latest",
                self.unknown
            );
        }
    }

    /// Writes every row.
    fn write(&self, out: &mut dyn RowOutput) -> Result<End, Stopped> {
        let store = &self.store;
        app::rows::write(
            &adapters::Known,
            &self.calls,
            &store.charts(),
            &store.groups(),
            &store.labels(),
            &store.prices(),
            out,
            &store.rules(),
            &store.subagents(),
        )
    }
}

/// The items as one text, with a space between them.
fn spaced<T: ToString>(items: impl Iterator<Item = T>) -> String {
    items
        .map(|item| item.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}
