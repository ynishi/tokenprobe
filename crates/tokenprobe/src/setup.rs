//! `setup`: what Claude Code is to be set to, so that it sends its events to `listen`, has the
//! tool `label`, and has its agent label every message (`hook`).
//!
//! ```text
//! setup ────────────> wanted ─> written out (show); nothing is changed
//! setup install ────> wanted + what is there ─> shown, asked ─> changed (install, settings)
//! setup uninstall ──> what was recorded ─> shown, asked ─> taken out
//! ```
//!
//! | module | holds |
//! |---|---|
//! | `wanted` | the values to set, and which hook is tokenprobe's |
//! | `show` | the text of `setup` |
//! | `install` | `install` and `uninstall`, and the record of what was put in |
//! | `settings` | the settings file of Claude Code |
//! | `client` | the MCP server as Claude Code has it, and its command |

mod client;
mod install;
mod settings;
mod show;
pub mod wanted;

use std::error::Error;
use std::path::Path;

use clap::Subcommand;

use wanted::Wanted;

/// What `setup` is to do beside writing what to set.
#[derive(Subcommand)]
pub enum Action {
    /// Set it in Claude Code: the variables and the hooks in its `settings.json`, and the MCP
    /// server with `claude mcp add`. All of it is shown first, and asked about.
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
    let program = std::env::current_exe()?;
    let ledger = std::path::absolute(ledger)?;
    let wanted = Wanted::of(&program, &ledger, port)?;
    match action {
        None => show::run(&wanted, port),
        Some(Action::Install { yes }) => install::install(&wanted, yes),
        Some(Action::Uninstall { yes }) => install::uninstall(&ledger, &wanted, yes),
    }
}
