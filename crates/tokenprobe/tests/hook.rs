//! `tokenprobe hook`, run as a program with a hook's input on its standard input,
//! in a repository made for the test with the real `git`: what it leaves in the
//! ledger, that it exits with 0 and writes nothing on standard output whatever
//! happens, and the one line it says on standard error.
//!
//! The repository, the ledger and the git the program runs are the ones of a
//! sandbox under the target directory; every other path in an input is made up.
#![cfg(feature = "cli")]

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use tokenprobe_core::app::ports::hook::SightingStore;
use tokenprobe_core::infra::fact_store::files::FileLedger;
use tokenprobe_core::infra::ledger::open;

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
#[path = "../../tokenprobe-core/tests/common/mod.rs"]
mod common;
use common::{Sandbox, text};

const SESSION: &str = "session-command";

/// What a run of the program left.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// A repository with one commit, and the directory of a ledger beside it.
struct Case {
    sandbox: Sandbox,
    repo: PathBuf,
    ledger_dir: PathBuf,
}

impl Case {
    /// None when the git that is run is older than the adapter's least version.
    fn new(name: &str) -> Option<Self> {
        let sandbox = Sandbox::new(name)?;
        let repo = sandbox.repo("work");
        sandbox.commit(&repo, "initial");
        let ledger_dir = sandbox.path("ledger");
        Some(Self {
            sandbox,
            repo,
            ledger_dir,
        })
    }

    /// Runs the program with `arguments` and `input` on its standard input, with no
    /// location variable and no variable of git's of the test run's, and the
    /// environment that isolates git from the settings of whoever runs the test.
    fn run(&self, arguments: &[&str], input: &[u8]) -> Run {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
        command
            .args(arguments)
            .env_remove("TOKENPROBE_LEDGER")
            .env_remove("XDG_DATA_HOME")
            .env_remove("HOME")
            .env_remove("APPDATA");
        for (name, _) in std::env::vars_os() {
            if name.to_str().is_some_and(|name| name.starts_with("GIT_")) {
                command.env_remove(name);
            }
        }
        command
            .envs(self.sandbox.env())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("the program runs");
        child
            .stdin
            .take()
            .expect("the program has a standard input")
            .write_all(input)
            .expect("the input is written");
        let output = child.wait_with_output().expect("the program ends");
        Run {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("standard output is text"),
            stderr: String::from_utf8(output.stderr).expect("standard error is text"),
        }
    }

    /// Runs `tokenprobe hook --ledger <the ledger>`.
    fn hook(&self, input: &Value) -> Run {
        self.run(
            &["hook", "--ledger", text(&self.ledger_dir)],
            input.to_string().as_bytes(),
        )
    }

    fn input(&self, event: &str, call: &str) -> Value {
        json!({
            "hook_event_name": event,
            "tool_name": "Bash",
            "session_id": SESSION,
            "cwd": text(&self.repo),
            "tool_use_id": call,
            "transcript_path": "/srv/tokenprobe-test/session.jsonl",
            "tool_input": { "command": "git commit --allow-empty -m made" }
        })
    }

    fn post(&self, call: &str, stdout: &str) -> Value {
        let mut input = self.input("PostToolUse", call);
        input["tool_response"] = json!({ "stdout": stdout, "stderr": "" });
        input
    }

    /// How many sightings the ledger holds, which the program made.
    fn sightings(&self) -> usize {
        FileLedger::open(&self.ledger_dir)
            .expect("the ledger opens")
            .sightings()
            .expect("the sightings are read")
            .items()
            .len()
    }

    /// How many unreadable inputs the ledger holds a record of.
    fn unreadable(&self) -> u64 {
        open(&self.ledger_dir)
            .expect("the ledger opens")
            .unreadable_count()
            .expect("counted")
    }
}

/// A run that ended with 0 and wrote nothing on standard output.
fn quiet(run: &Run) {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "", "standard output of a hook is empty");
}

/// The one line the run wrote on standard error, after `tokenprobe: notice: `.
fn the_notice(run: &Run) -> &str {
    assert!(run.stderr.ends_with('\n'), "{:?}", run.stderr);
    let line = run.stderr.trim_end_matches('\n');
    assert!(!line.contains('\n'), "{line:?}");
    line.strip_prefix("tokenprobe: notice: ")
        .unwrap_or_else(|| panic!("not a notice: {line:?}"))
}

#[test]
fn a_pair_before_and_after_a_call_that_made_a_commit_leaves_one_sighting() {
    let Some(case) = Case::new("pair") else {
        return;
    };

    let before = case.hook(&case.input("PreToolUse", "toolu_command"));
    quiet(&before);
    assert_eq!(before.stderr, "");
    let printed = case.sandbox.commit(&case.repo, "second");
    let after = case.hook(&case.post("toolu_command", &printed));
    quiet(&after);
    assert_eq!(after.stderr, "");

    assert_eq!(case.sightings(), 1);
    assert_eq!(case.unreadable(), 0);
}

#[test]
fn the_ledger_given_before_the_name_of_hook_is_read_too_and_json_changes_nothing() {
    let Some(case) = Case::new("ledger_before_the_name") else {
        return;
    };

    let input = case.input("PreToolUse", "toolu_json").to_string();
    let run = case.run(
        &["--ledger", text(&case.ledger_dir), "--json", "hook"],
        input.as_bytes(),
    );
    quiet(&run);
    assert_eq!(run.stderr, "");
    assert!(case.ledger_dir.join("marks").exists(), "a mark was kept");
}

#[test]
fn an_input_that_cannot_be_read_is_recorded_and_said_in_one_line() {
    let Some(case) = Case::new("unreadable") else {
        return;
    };

    let run = case.run(&["hook", "--ledger", text(&case.ledger_dir)], b"{");
    quiet(&run);
    let notice = the_notice(&run);
    assert!(
        notice.starts_with("the hook input could not be read and is recorded as unreadable"),
        "{notice}"
    );
    assert_eq!(case.unreadable(), 1);
    assert_eq!(case.sightings(), 0);
}

#[test]
fn a_ledger_that_cannot_be_opened_is_said_in_one_line_and_the_input_is_read() {
    let Some(case) = Case::new("cannot_open") else {
        return;
    };
    let file = case.sandbox.path("not-a-directory");
    fs::write(&file, b"a file").expect("the file is written");

    let big = vec![b'a'; 300_000];
    let run = case.run(&["hook", "--ledger", text(&file)], &big);
    quiet(&run);
    let notice = the_notice(&run);
    assert!(notice.contains("cannot be opened"), "{notice}");
}

#[test]
fn a_wrong_argument_after_hook_is_one_line_and_exit_0_and_the_input_is_read() {
    let Some(case) = Case::new("usage_error") else {
        return;
    };

    let input = vec![b'a'; 300_000];
    for arguments in [
        &["hook", "--unknown"][..],
        &["--ledger", "/srv/ledger", "hook", "--unknown"][..],
        &["hook", "--ledgr", "/srv/ledger"][..],
    ] {
        let run = case.run(arguments, &input);
        quiet(&run);
        let notice = the_notice(&run);
        assert!(
            notice.starts_with(
                "the arguments of hook are not understood, and the hook input was not taken in: "
            ),
            "{arguments:?}: {notice}"
        );
    }
}

#[test]
fn the_usage_error_of_another_command_is_the_parsers_with_exit_2() {
    let Some(case) = Case::new("other_usage_error") else {
        return;
    };

    for arguments in [
        &["report", "--unknown"][..],
        // An error before the name of `hook` that hides it stays the parser's.
        &["--ledgr", "/srv/ledger", "hook"][..],
        &["--ledger", "hook"][..],
    ] {
        let run = case.run(arguments, b"");
        assert_eq!(run.code, Some(2), "{arguments:?}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{arguments:?}");
        assert!(
            run.stderr.contains("error:"),
            "{arguments:?}: {}",
            run.stderr
        );
    }
}

#[test]
fn the_help_of_hook_is_printed_on_standard_output_as_for_every_command() {
    // No repository and no ledger: the help reads nothing.
    let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .args(["hook", "--help"])
        .stdin(Stdio::null())
        .output()
        .expect("the program runs");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).expect("standard output is text");
    assert!(stdout.contains("hook"), "{stdout}");
    assert!(output.stderr.is_empty());
}
