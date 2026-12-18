//! `tokenprobe setup --print`, run as a program: it shows what to set, the
//! settings of the hooks, how to undo it, and that it changes nothing.
#![cfg(feature = "cli")]

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

const NAMES: [&str; 4] = [
    "CLAUDE_CODE_ENABLE_TELEMETRY",
    "OTEL_LOGS_EXPORTER",
    "OTEL_EXPORTER_OTLP_PROTOCOL",
    "OTEL_EXPORTER_OTLP_ENDPOINT",
];

/// What a run left.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs the program in an empty working directory of its own, with no
/// location variable, and returns what it printed and whether it left a file.
fn tokenprobe(name: &str, arguments: &[&str]) -> (Run, bool) {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("setup")
        .join(name);
    if directory.exists() {
        fs::remove_dir_all(&directory).expect("the old directory is removed");
    }
    fs::create_dir_all(&directory).expect("the directory is created");
    let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .current_dir(&directory)
        .args(arguments)
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA")
        .output()
        .expect("the program runs");
    let left_something = fs::read_dir(&directory)
        .expect("the directory is read")
        .next()
        .is_some();
    (
        Run {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("text"),
            stderr: String::from_utf8(output.stderr).expect("text"),
        },
        left_something,
    )
}

fn has_line(text: &str, line: &str) {
    assert!(
        text.lines().any(|candidate| candidate == line),
        "no line {line:?} in\n{text}"
    );
}

#[test]
fn the_text_has_the_four_variables_the_undo_and_that_it_changes_nothing() {
    let (run, left_something) = tokenprobe("text", &["setup", "--print"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert!(!left_something, "the command wrote a file");

    has_line(&run.stdout, "export CLAUDE_CODE_ENABLE_TELEMETRY=1");
    has_line(&run.stdout, "export OTEL_LOGS_EXPORTER=otlp");
    has_line(&run.stdout, "export OTEL_EXPORTER_OTLP_PROTOCOL=http/json");
    has_line(
        &run.stdout,
        "export OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318",
    );
    for name in NAMES {
        has_line(&run.stdout, &format!("unset {name}"));
    }
    // Someone who had set a value before is told to restore it.
    assert!(run.stdout.contains("restore its earlier value"));
    // No metrics exporter is asked for.
    assert!(!run.stdout.contains("METRICS"), "{}", run.stdout);
    assert!(
        run.stdout
            .lines()
            .any(|line| line.starts_with('#') && line.contains("changes nothing")),
        "{}",
        run.stdout
    );
}

/// The hook command `setup` prints: the absolute path of the program that ran,
/// as the operating system tells it, and `hook`; written as one word of a shell
/// (quoted when it holds a character a shell reads).
fn hook_command() -> String {
    let path = fs::canonicalize(env!("CARGO_BIN_EXE_tokenprobe")).expect("the program has a path");
    let path = path.to_str().expect("a text path");
    let plain = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+:@%,=~".contains(c));
    if plain {
        format!("{path} hook")
    } else {
        format!("'{}' hook", path.replace('\'', r"'\''"))
    }
}

/// The removal sentence names the four events, in the order the settings list them.
const EVENTS: &str = "PreToolUse, PostToolUse, PostToolUseFailure, UserPromptSubmit";

/// The four events: the one before a tool call, with the matcher of every tool
/// whose calls are tied, the two after a Bash call, each with the matcher `Bash`,
/// each with the one entry that runs the command, and `UserPromptSubmit`, which is
/// of no tool and has the same entry without a matcher.
fn expected_settings() -> Value {
    let entry = json!([{
        "matcher": "Bash",
        "hooks": [{ "type": "command", "command": hook_command(), "timeout": 10 }]
    }]);
    let before_entry = json!([{
        "matcher": "Bash|Agent|SendMessage|mcp__tokenprobe__work_start|mcp__tokenprobe__work_continue|mcp__tokenprobe__work_stop|mcp__tokenprobe__work_say",
        "hooks": [{ "type": "command", "command": hook_command(), "timeout": 10 }]
    }]);
    let prompt_entry = json!([{
        "hooks": [{ "type": "command", "command": hook_command(), "timeout": 10 }]
    }]);
    json!({
        "hooks": {
            "PreToolUse": before_entry,
            "PostToolUse": entry,
            "PostToolUseFailure": entry,
            "UserPromptSubmit": prompt_entry
        }
    })
}

#[test]
fn the_text_has_the_settings_of_the_hooks_as_json_and_how_to_remove_them() {
    let (run, left_something) = tokenprobe("hooks_text", &["setup", "--print"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert!(!left_something, "the command wrote a file");

    let command = hook_command();
    let lines: Vec<&str> = run.stdout.lines().collect();
    let start = lines
        .iter()
        .position(|line| {
            line.starts_with(&format!(
                "# To let `{command}` see the commits of Bash calls and keep the ids of each \
                 prompt submitted and of the prompt each call of Bash, Agent, SendMessage and \
                 tokenprobe's tools was made in, merge this into"
            ))
        })
        .expect("the explanation of the settings");
    // The order of a change from an earlier tokenprobe.
    assert_eq!(
        lines.last().copied(),
        Some(
            "# When you change from an earlier tokenprobe: first replace every tokenprobe \
             that reads the ledger, then these settings, then import the transcripts again."
        )
    );
    let end = lines
        .iter()
        .position(|line| line.starts_with("# To remove them"))
        .expect("the explanation of the removal");
    // The settings are the lines between the two explanations, as JSON.
    let settings: Value =
        serde_json::from_str(&lines[start + 1..end].join("\n")).expect("the settings are JSON");
    assert_eq!(settings, expected_settings());

    assert_eq!(
        lines[end],
        format!(
            "# To remove them, delete from each of the lists of the events \
             ({EVENTS}) under \"hooks\" the entry whose \
             command is `{command}`, and keep the others."
        )
    );
    // The event of a prompt is of no tool, so its entry has no matcher.
    assert!(
        settings["hooks"]["UserPromptSubmit"][0]
            .get("matcher")
            .is_none()
    );
    // The ledger is given after `hook`, and an absolute path.
    assert!(
        lines.iter().any(|line| line.starts_with('#')
            && line.contains(&format!("`{command} --ledger <absolute path>`"))),
        "{}",
        run.stdout
    );
}

#[test]
fn the_hook_command_is_the_absolute_path_of_the_program_that_ran() {
    let (run, _) = tokenprobe("absolute", &["--json", "setup", "--print"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    // The path is known, so there is nothing to say on standard error.
    assert_eq!(run.stderr, "");
    let document: Value = serde_json::from_str(&run.stdout).expect("one JSON document");
    let command = document["hook_settings"]["hooks"]["PreToolUse"][0]["hooks"][0]["command"]
        .as_str()
        .expect("a command");
    assert!(
        command.starts_with('/') || command.starts_with('\'') || command.contains(":\\"),
        "{command}"
    );
    assert!(command.ends_with(" hook"), "{command}");
    assert!(command.contains("tokenprobe"), "{command}");
    assert!(!command.starts_with("tokenprobe "), "{command}");
    assert_eq!(command, hook_command());
}

#[test]
fn the_port_given_is_the_one_in_the_endpoint() {
    let (run, _) = tokenprobe("port", &["setup", "--print", "--port", "4400"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    has_line(
        &run.stdout,
        "export OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4400",
    );
}

#[test]
fn the_json_is_one_document_with_the_same_content() {
    let (run, _) = tokenprobe("json", &["--json", "setup", "--print"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(run.stdout.matches('\n').count(), 1, "{:?}", run.stdout);
    let document: Value = serde_json::from_str(&run.stdout).expect("one JSON document");
    assert_eq!(document["v"], 1);

    let variables = document["variables"].as_array().expect("a list");
    let names: Vec<&Value> = variables.iter().map(|variable| &variable["name"]).collect();
    assert_eq!(names, NAMES);
    assert_eq!(variables[0]["value"], "1");
    assert_eq!(variables[1]["value"], "otlp");
    assert_eq!(variables[2]["value"], "http/json");
    assert_eq!(variables[3]["value"], "http://127.0.0.1:4318");

    let export: Vec<&str> = document["export"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|line| line.as_str().expect("a text"))
        .collect();
    assert_eq!(
        export[3],
        "export OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318"
    );
    let unset: Vec<&str> = document["unset"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|line| line.as_str().expect("a text"))
        .collect();
    assert_eq!(
        unset,
        NAMES
            .map(|name| format!("unset {name}"))
            .iter()
            .collect::<Vec<_>>()
    );
    assert!(
        document["notice"]
            .as_str()
            .expect("a text")
            .contains("changes nothing")
    );

    // The settings of the hooks are the value to merge, whole, and how to remove
    // them is the sentence of the text.
    assert_eq!(document["hook_settings"], expected_settings());
    assert_eq!(
        document["remove_hooks"],
        format!(
            "To remove them, delete from each of the lists of the events \
             ({EVENTS}) under \"hooks\" the entry whose \
             command is `{}`, and keep the others.",
            hook_command()
        )
    );
}

#[test]
fn the_port_does_not_change_the_settings_of_the_hooks() {
    let (run, _) = tokenprobe(
        "hooks_port",
        &["--json", "setup", "--print", "--port", "4400"],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let document: Value = serde_json::from_str(&run.stdout).expect("one JSON document");
    assert_eq!(document["hook_settings"], expected_settings());
}

#[test]
fn without_print_it_is_a_usage_error_with_exit_2() {
    let (run, left_something) = tokenprobe("no_print", &["setup"]);
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("--print"), "{}", run.stderr);
    assert!(!left_something);
}

#[test]
fn port_0_has_no_endpoint_to_show_and_is_a_usage_error() {
    let (run, _) = tokenprobe("port_0", &["setup", "--print", "--port", "0"]);
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
}
