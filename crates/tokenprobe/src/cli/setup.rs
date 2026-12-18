//! `setup --print`: shows what to set so that Claude Code sends its events to
//! `listen` and runs `hook`, and how to undo it (REQ-38). It changes nothing: it
//! prints, and setting the variables and the settings is the user's.
//!
//! ```text
//! Args (--print, --port) ──> variables(port) ──────────────────┐
//!                                 │                            ├─> SetupOutput ──> text | JSON
//!                                 └─ endpoint(port) from listen  │
//! Environment::executable ──> command_of ─> `<absolute path> HOOK`        │
//!   (none: `PROGRAM HOOK` and a notice)                                    │
//!                            hook_settings(command, timeout) ──────────────┤
//!                                 └─ the adapter's: the words of Claude Code's settings
//!                                    (the matcher before a tool names tokenprobe's tools)
//! Environment::executable ──> server_of ─> {"mcpServers":{"tokenprobe":     │
//!                               {"command":<path>,"args":["mcp"]}}}         │
//!                               and `claude mcp add … -- <path> mcp` ───────┘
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
//!   command and the time a hook may take. The command is the absolute path of
//!   the running executable (canonicalized by `main`, which alone reads it from
//!   the process) and the name [`super::args::HOOK`] the arguments are defined
//!   with, so that it runs wherever Claude Code is started, and not only where
//!   `tokenprobe` is on the `PATH`. A path with a character a shell reads is
//!   quoted. When the path cannot be told or is not text, the command is the
//!   names [`super::args::PROGRAM`] and [`super::args::HOOK`], and a notice on
//!   standard error says so. `--port` does not change them.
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

use std::path::Path;

use serde_json::json;
use tokenprobe::infra::claude_code::hook_settings;
use tokenprobe::infra::work_tools::SERVER;

use super::args::{HOOK, MCP, PROGRAM};
use super::error::CliError;
use super::listen::endpoint;
use super::output::{McpServerSettings, SetupOutput};

/// How long Claude Code lets a hook run, in seconds. Left to its default, a hook
/// that stops would hold the agent for ten minutes (ADR-80).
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

/// The sentence that says the hook command is the bare name of the program,
/// because the path of the running executable could not be told.
const BARE_NAME_NOTICE: &str = "the path of this executable could not be worked out, so the hook \
command is written as `tokenprobe hook`, which Claude Code can run only where tokenprobe is on the \
PATH; write the absolute path of tokenprobe there instead";

/// `text` as one word of a shell: as it is when it holds only characters a shell
/// reads as themselves, and in single quotes otherwise.
fn shell_word(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+:@%,=~".contains(c));
    if plain {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// The command of the hook, and the notice that goes with it when it had to be
/// the bare name: the absolute path of the running executable, which Claude Code
/// can run wherever it starts, and `tokenprobe hook` when that path is not known
/// or is not text.
fn command_of(executable: Option<&Path>) -> (String, Option<&'static str>) {
    match executable.and_then(Path::to_str) {
        Some(path) => (format!("{} {HOOK}", shell_word(path)), None),
        None => (format!("{PROGRAM} {HOOK}"), Some(BARE_NAME_NOTICE)),
    }
}

/// How the server of `mcp` is registered: the same program as the hook's
/// command, `mcp` as its argument, under the name [`SERVER`] the hooks' matcher
/// and the tools' names are made from (ADR-112). A file of servers names a
/// program and its arguments apart, so the path is written as it is there, and
/// as one word of a shell in the command of the agent.
fn server_of(executable: Option<&Path>) -> McpServerSettings {
    let program = executable.and_then(Path::to_str).unwrap_or(PROGRAM);
    McpServerSettings {
        settings: json!({"mcpServers": {SERVER: {"command": program, "args": [MCP]}}}),
        add_command: format!(
            "claude mcp add --scope user {SERVER} -- {} {MCP}",
            shell_word(program)
        ),
    }
}

/// What `setup --print` shows for `port`, and the notices it has: the hook
/// command, and the command of the server of `mcp`, are written with the
/// absolute path of `executable`, the running program, or, when it is not
/// known, with its bare name and a notice that says so.
pub(super) fn run(
    port: u16,
    executable: Option<&Path>,
) -> Result<(SetupOutput, Vec<String>), CliError> {
    let (command, notice) = command_of(executable);
    let settings = hook_settings(&command, HOOK_TIMEOUT_SECONDS);
    let output = SetupOutput::new(variables(port), settings, command, server_of(executable))?;
    Ok((output, notice.map(str::to_owned).into_iter().collect()))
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
    fn the_command_of_the_hook_is_the_absolute_path_of_the_running_program_and_the_name_of_the_command()
     {
        let executable = Path::new("/opt/tools/bin/tokenprobe");
        let (output, notices) = run(4318, Some(executable)).expect("made");
        assert_eq!(notices, Vec::<String>::new());
        assert_eq!(
            output
                .text()
                .matches("`/opt/tools/bin/tokenprobe hook`")
                .count(),
            2,
            "{}",
            output.text()
        );
        assert!(
            !output.text().contains("`tokenprobe hook`"),
            "{}",
            output.text()
        );
    }

    #[test]
    fn a_path_with_a_character_a_shell_reads_is_quoted_in_the_command() {
        let (command, notice) = command_of(Some(Path::new("/home/some one/it's/tokenprobe")));
        assert_eq!(command, r"'/home/some one/it'\''s/tokenprobe' hook");
        assert_eq!(notice, None);
        let (plain, _) = command_of(Some(Path::new("/usr/local/bin/tokenprobe")));
        assert_eq!(plain, "/usr/local/bin/tokenprobe hook");
    }

    #[test]
    fn without_the_path_of_the_program_the_command_is_its_bare_name_and_a_notice_says_so() {
        let (output, notices) = run(4318, None).expect("made");
        assert_eq!(
            output.text().matches("`tokenprobe hook`").count(),
            2,
            "{}",
            output.text()
        );
        assert_eq!(notices, vec![BARE_NAME_NOTICE.to_owned()]);
        assert!(BARE_NAME_NOTICE.contains("could not be worked out"));
    }

    #[test]
    fn the_server_is_registered_with_the_program_of_the_hook_and_the_argument_mcp() {
        let executable = Path::new("/opt/tools/bin/tokenprobe");
        let server = server_of(Some(executable));
        assert_eq!(
            server.settings,
            json!({"mcpServers": {"tokenprobe": {"command": "/opt/tools/bin/tokenprobe", "args": ["mcp"]}}})
        );
        assert_eq!(
            server.add_command,
            "claude mcp add --scope user tokenprobe -- /opt/tools/bin/tokenprobe mcp"
        );
        // The hook's command runs the same program.
        let (command, _) = command_of(Some(executable));
        assert!(command.starts_with("/opt/tools/bin/tokenprobe "));
        // Without the path, the bare name, as for the hook.
        assert_eq!(
            server_of(None).settings["mcpServers"]["tokenprobe"]["command"],
            json!("tokenprobe")
        );
    }

    #[test]
    fn the_matcher_of_the_hook_before_a_tool_names_tokenprobe_s_four_tools() {
        let (output, _) = run(4318, Some(Path::new("/opt/tools/bin/tokenprobe"))).expect("made");
        for name in [
            "mcp__tokenprobe__work_start",
            "mcp__tokenprobe__work_continue",
            "mcp__tokenprobe__work_stop",
            "mcp__tokenprobe__work_say",
        ] {
            assert!(output.text().contains(name), "{name}: {}", output.text());
        }
        assert!(!output.text().contains("mcp__tokenprobe__work_status"));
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
