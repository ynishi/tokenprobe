//! `setup --print`: shows what to set so that Claude Code sends its events to
//! `listen`, and how to undo it (REQ-38). It changes nothing: it prints, and
//! setting the variables is the user's.
//!
//! ```text
//! Args (--print, --port) ──> variables(port) ──> SetupOutput ──> text | JSON
//!                                 │
//!                                 └─ endpoint(port) from listen: the one definition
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
//! - Nothing is read from or written to the environment, a file or the ledger.
//!
//! # Errors
//!
//! None: there is nothing that can fail. `--print` is required by the argument
//! parser, so `setup` without it is a usage error, and there is no way to have
//! the command write the settings.

use super::listen::endpoint;
use super::output::SetupOutput;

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
pub(super) fn run(port: u16) -> SetupOutput {
    SetupOutput::new(variables(port))
}

#[cfg(test)]
mod tests {
    use super::*;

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
