//! `setup`: what Claude Code is to be set to, so that it sends its events to `listen`, has the
//! tool `label`, lets the agent use it without asking, has its agent label every message
//! (`hook`), and tells `listen` by hooks of the type `http` where each tool call runs and where a
//! run ends.
//!
//! ```text
//! setup ────────────> wanted ─> written out (show); nothing is changed
//! setup install ────> wanted + what is there ─> shown, asked ─> changed ─> is `listen` there?
//! setup uninstall ──> what was recorded ─> shown, asked ─> taken out
//! ```
//!
//! | module | holds |
//! |---|---|
//! | `show` | the text of `setup` |
//! | `install` | `install` and `uninstall`, and the record of what was put in |
//!
//! The values to set, the settings file and the MCP server as Claude Code has it are in
//! [`crate::adapters::claude_code::settings`].

mod install;
mod show;

use std::error::Error;
use std::path::Path;

use crate::adapters::claude_code::settings::wanted::Wanted;
use clap::Subcommand;

use crate::{listen, system};

/// What `setup` is to do beside writing what to set.
#[derive(Subcommand)]
pub enum Action {
    /// Set it in Claude Code: the variables, the permissions and the hooks in its `settings.json`,
    /// and the MCP server with `claude mcp add`. All of it is shown first, and asked about.
    Install {
        /// Do not ask.
        #[arg(long)]
        yes: bool,
    },
    /// Take out what `install` put in, after showing it and asking.
    Uninstall {
        /// Do not ask.
        #[arg(long)]
        yes: bool,
    },
}

/// Writes, puts in or takes out the settings for a ledger and a port.
pub fn run(ledger: &Path, port: u16, action: Option<Action>) -> Result<(), Box<dyn Error>> {
    let wanted = wanted(ledger, port)?;
    match action {
        None => show::run(&wanted, port),
        Some(Action::Install { yes }) => {
            install::install(&wanted, yes)?;
            install::say_listen(&wanted, port, system::store(ledger).path())
        }
        Some(Action::Uninstall { yes }) => {
            install::uninstall(&std::path::absolute(ledger)?, &wanted, yes)
        }
    }
}

/// What is wanted for this program, a ledger and a port. The program is named by the path it was
/// started by, a link as it is, so that what is set goes on to name it after an update.
pub fn wanted(ledger: &Path, port: u16) -> Result<Wanted, Box<dyn Error>> {
    let program = listen::program::started()?;
    let ledger = std::path::absolute(ledger)?;
    Ok(Wanted::of(
        &program,
        &ledger,
        &listen::endpoint(port),
        port,
    )?)
}
