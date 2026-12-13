//! `setup --print`: shows what to set so that Claude Code sends its events to
//! `listen` and runs `hook`, and how to undo it (REQ-38). It changes nothing: it
//! prints, and setting the variables and the settings is the user's.
//!
//! ```text
//! Args (--print, --port) ──> variables(port) ──────────────────┐
//!                                 │                            ├─> SetupOutput ──> text | JSON
//!                                 └─ endpoint(port) from listen  │
//!                            hook_settings(PROGRAM HOOK, timeout) ┘
//!                                 └─ the adapter's: the words of Claude Code's settings
//! ```
//!
//! Invariants:
//!
//! - The variables are the ones receiving needs and no more: the switch that
//!   turns the export on, the logs exporter, the protocol and the endpoint.
//!   The metrics exporter is not among them, since metrics are not used.
//! - The endpoint is made by [`super::listen::endpoint`], the function `listen`
//!   announces its address with, and the default port is
//!   [`super::listen::DEFAULT_PORT`], so the two cannot drift apart.
//! - The settings of the hooks are made by the adapter of Claude Code
//!   (`hook_settings`), which alone knows their words; this module gives it the
//!   command, made of the names [`super::args::PROGRAM`] and
//!   [`super::args::HOOK`] that the arguments are defined with, and the time a
//!   hook may take. `--port` does not change them.
//! - A hook that is stopped is not left to hold the agent for long: the timeout
//!   is at least twice the time the hook waits for git
//!   ([`tokenprobe::infra::git::GitRepositories::DEFAULT_BUDGET`]), so that the
//!   reading of the input and the writing of the ledger have as much room as git.
//! - Nothing is read from or written to the environment, a file or the ledger.
//!
//! # Errors
//!
//! The settings are written as text by serde, which cannot fail for them, and the
//! one error is that, [`CliError::Json`]. `--print` is required by the argument
//! parser, so `setup` without it is a usage error, and there is no way to have
//! the command write the settings.

use tokenprobe::infra::claude_code::hook_settings;

use super::args::{HOOK, PROGRAM};
use super::error::CliError;
use super::listen::endpoint;
use super::output::SetupOutput;

/// How long Claude Code lets a hook run, in seconds. Left to its default, a hook
/// that stops would hold the agent for ten minutes (ADR-64).
const HOOK_TIMEOUT_SECONDS: u32 = 10;

/// The variables to set, in the order they are shown, for a `listen` on `port`.
fn variables(port: u16) -> Vec<(&'static str, String)> {
    vec![
        ("CLAUDE_CODE_ENABLE_TELEMETRY", "1".to_owned()),
        ("OTEL_LOGS_EXPORTER", "otlp".to_owned()),
        ("OTEL_EXPORTER_OTLP_PROTOCOL", "http/json".to_owned()),
        ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint(port)),
    ]
}

/// What `setup --print` shows for `port`.
pub(super) fn run(port: u16) -> Result<SetupOutput, CliError> {
    let command = format!("{PROGRAM} {HOOK}");
    let settings = hook_settings(&command, HOOK_TIMEOUT_SECONDS);
    SetupOutput::new(variables(port), settings, command)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokenprobe::infra::git::GitRepositories;

    use super::*;

    #[test]
    fn a_hook_may_take_at_least_twice_as_long_as_it_waits_for_git() {
        let timeout = Duration::from_secs(u64::from(HOOK_TIMEOUT_SECONDS));
        assert!(timeout >= GitRepositories::DEFAULT_BUDGET * 2);
    }

    #[test]
    fn the_command_of_the_hook_is_the_program_and_the_name_of_the_command() {
        let output = run(4318).expect("made");
        assert_eq!(
            output.text().matches("`tokenprobe hook`").count(),
            2,
            "{}",
            output.text()
        );
    }

    #[test]
    fn the_endpoint_variable_is_the_one_listen_announces() {
        let variables = variables(4319);
        let endpoint_variable = variables
            .iter()
            .find(|(name, _)| *name == "OTEL_EXPORTER_OTLP_ENDPOINT")
            .expect("the endpoint is set");
        assert_eq!(endpoint_variable.1, endpoint(4319));
    }

    #[test]
    fn no_metrics_exporter_is_among_the_variables() {
        assert!(
            variables(1)
                .iter()
                .all(|(name, _)| !name.contains("METRICS"))
        );
    }
}
