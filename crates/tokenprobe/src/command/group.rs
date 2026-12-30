//! `group`: names for some tags.

use std::io::{self, Write};
use std::path::Path;

use clap::Subcommand;
use tokenprobe_core::app;
use tokenprobe_core::domain::words::GroupName;

use super::label::{tags, word};
use super::spaced;
use crate::Outcome;
use crate::system;

#[derive(Subcommand)]
pub enum GroupAction {
    /// Every group.
    List,
    /// Say all the tags a group gathers.
    Set { name: String, tags: Vec<String> },
}

impl GroupAction {
    /// Whether it does nothing but write out.
    pub fn only_writes_out(&self) -> bool {
        match self {
            GroupAction::List => true,
            GroupAction::Set { .. } => false,
        }
    }
}

pub fn run(ledger: &Path, action: GroupAction) -> Outcome<()> {
    let store = system::store(ledger);
    match action {
        GroupAction::List => {
            let mut out = io::stdout().lock();
            for group in app::group::all(&store.groups())? {
                writeln!(out, "{}: {}", group.name(), spaced(group.tags().iter()))?;
            }
        }
        GroupAction::Set { name, tags: texts } => {
            let name = word("the name of the group", GroupName::new(&name))?;
            let tags = tags(&texts).map_err(|why| format!("a tag of the group: {why}"))?;
            app::group::say(name, tags, &mut store.groups())?;
        }
    }
    Ok(())
}
