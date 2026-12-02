//! The `tokenprobe` command, run as a program over the core's synthetic
//! fixtures (made-up data; see their README), each test with a ledger
//! directory of its own under the target directory.
#![cfg(feature = "cli")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const NESTED_SESSION: &str = "e1000000-0000-4000-8000-000000000000";
const CHILD: &str = "a0123456789abcdef";
const GRANDCHILD: &str = "a1111111111111111";
const NOTICE: &str = "Neither the reported cost nor a computed cost is a bill.";

/// The directory of the fixture `name`.
fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code"
    ))
    .join(name)
}

/// An empty directory for the test `name`, to hold a ledger.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cli")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// What a run of the program left.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs the program with no location variable in its environment, so a test
/// that gives no location cannot reach a default one.
fn tokenprobe(arguments: &[&str], variables: &[(&str, &Path)]) -> Run {
    tokenprobe_in(None, arguments, variables)
}

/// Like [`tokenprobe`], with `directory` as the program's working directory.
fn tokenprobe_in(directory: Option<&Path>, arguments: &[&str], variables: &[(&str, &Path)]) -> Run {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    if let Some(directory) = directory {
        command.current_dir(directory);
    }
    command
        .args(arguments)
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA");
    for (name, value) in variables {
        command.env(name, value);
    }
    let output = command.output().expect("the program runs");
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("standard output is text"),
        stderr: String::from_utf8(output.stderr).expect("standard error is text"),
    }
}

/// Runs `tokenprobe --ledger <ledger> [--json] <arguments>`.
fn in_ledger(ledger: &Path, json: bool, arguments: &[&str]) -> Run {
    let mut all = vec!["--ledger", ledger.to_str().expect("a text path")];
    if json {
        all.push("--json");
    }
    all.extend_from_slice(arguments);
    tokenprobe(&all, &[])
}

/// The one JSON document a successful `--json` run printed.
fn document(run: &Run) -> Value {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    assert!(run.stdout.ends_with('\n'), "{:?}", run.stdout);
    assert_eq!(run.stdout.matches('\n').count(), 1, "{:?}", run.stdout);
    serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
}

/// A failed run: exit 2, nothing on standard output, one `tokenprobe: ` line on
/// standard error. Returns that line.
fn failure(run: &Run) -> &str {
    assert_eq!(
        run.code,
        Some(2),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stdout, "");
    assert!(run.stderr.ends_with('\n'), "{:?}", run.stderr);
    let line = run.stderr.trim_end_matches('\n');
    assert!(!line.contains('\n'), "{line:?}");
    assert!(line.starts_with("tokenprobe: "), "{line:?}");
    line
}

/// A ledger with the fixture `case` imported.
fn imported(name: &str, case: &str) -> PathBuf {
    let ledger = fresh_dir(name);
    let run = in_ledger(
        &ledger,
        true,
        &["import", fixture(case).to_str().expect("a text path")],
    );
    document(&run);
    ledger
}

fn report(ledger: &Path, arguments: &[&str]) -> Value {
    let mut all = vec!["report"];
    all.extend_from_slice(arguments);
    document(&in_ledger(ledger, true, &all))
}

const KINDS: [&str; 5] = ["input", "output", "cache_read", "cache_write", "total"];

// ---- import -----------------------------------------------------------------

#[test]
fn importing_the_nested_session_stores_four_calls_and_importing_again_stores_none() {
    let ledger = fresh_dir("import_nested");
    let path = fixture("nested");
    let arguments = ["import", path.to_str().expect("a text path")];

    let first = document(&in_ledger(&ledger, true, &arguments));
    assert_eq!(first["v"], 1);
    assert_eq!(
        first["ledger"]["path"],
        ledger.to_str().expect("a text path")
    );
    assert_eq!(first["ledger"]["from"], "argument");
    assert_eq!(first["stored"], 4);
    assert_eq!(first["already_there"], 0);
    assert_eq!(first["differing"], 0);
    assert_eq!(first["unreadable"], 0);
    assert_eq!(first["unreadable_records"], 0);
    assert_eq!(first["without_prompt"], 0);
    // The three user lines are of another kind than a response.
    assert_eq!(first["lines_not_about_a_call"]["other_kinds"], 3);
    assert_eq!(first["lines_not_about_a_call"]["without_call_key"], 0);
    assert_eq!(first["lines_not_about_a_call"]["repeated"], 0);

    let second = document(&in_ledger(&ledger, true, &arguments));
    assert_eq!(second["stored"], 0);
    assert_eq!(second["already_there"], first["stored"]);
    assert_eq!(second["differing"], 0);
}

// ---- report -----------------------------------------------------------------

#[test]
fn the_report_of_the_nested_session_has_its_totals_and_three_runs_that_add_up() {
    let ledger = imported("report_nested", "nested");
    let report = report(&ledger, &[]);

    assert_eq!(report["v"], 1);
    assert_eq!(
        report["ledger"]["path"],
        ledger.to_str().expect("a text path")
    );
    assert_eq!(report["ledger"]["from"], "argument");
    assert_eq!(report["session"], Value::Null);
    assert_eq!(report["calls"], 4);
    assert_eq!(report["without_prompt"], 0);
    assert_eq!(report["unreadable_records"], 0);

    let tokens = &report["totals"]["tokens"];
    assert_eq!(tokens["value"]["input"], 1111);
    assert_eq!(tokens["value"]["output"], 2222);
    assert_eq!(tokens["value"]["cache_read"], 3333);
    assert_eq!(tokens["value"]["cache_write"], 4444);
    assert_eq!(tokens["value"]["total"], 11110);
    assert_eq!(tokens["counted"], 4);
    assert_eq!(tokens["absent"], 0);
    let split = &report["totals"]["cache_write_split"];
    assert_eq!(split["value"]["five_minutes"], 1667);
    assert_eq!(split["value"]["one_hour"], 2777);
    assert_eq!(split["counted"], 4);
    assert_eq!(split["absent"], 0);
    // The fixtures carry no cost: all four are absent, none is added as zero.
    let cost = &report["totals"]["reported_cost"];
    assert_eq!(cost["value"], Value::Null);
    assert_eq!(cost["counted"], 0);
    assert_eq!(cost["absent"], 4);

    let findings = &report["findings"];
    for kind in [
        "tokens_differ",
        "split_differs",
        "several_transcript_observations",
        "fields_differ",
        "split_mismatch",
        "differing_received",
    ] {
        assert_eq!(findings[kind], 0, "{kind}");
    }
    assert_eq!(report["cost"]["computed"]["state"], "not_computed");
    assert_eq!(report["cost"]["computed"]["reason"], "no price table");
    assert_eq!(report["cost"]["notice"], NOTICE);

    let runs = report["runs"].as_array().expect("runs is a list");
    assert_eq!(runs.len(), 3);
    for run in runs {
        assert_eq!(run["session"], NESTED_SESSION);
    }

    // The main run.
    assert_eq!(runs[0]["run"]["kind"], "main");
    assert_eq!(runs[0]["calls"], 1);
    assert_eq!(runs[0]["tokens"]["value"]["input"], 1);
    assert_eq!(runs[0]["tokens"]["value"]["total"], 10);
    // The agent the main run started.
    assert_eq!(runs[1]["run"]["kind"], "agent");
    assert_eq!(runs[1]["run"]["id"], CHILD);
    assert_eq!(runs[1]["run"]["parent"]["kind"], "main");
    assert_eq!(runs[1]["calls"], 2);
    assert_eq!(runs[1]["tokens"]["value"]["input"], 110);
    assert_eq!(runs[1]["tokens"]["value"]["output"], 220);
    assert_eq!(runs[1]["tokens"]["value"]["cache_read"], 330);
    assert_eq!(runs[1]["tokens"]["value"]["cache_write"], 440);
    assert_eq!(runs[1]["tokens"]["value"]["total"], 1100);
    // The agent that agent started.
    assert_eq!(runs[2]["run"]["kind"], "agent");
    assert_eq!(runs[2]["run"]["id"], GRANDCHILD);
    assert_eq!(runs[2]["run"]["parent"]["kind"], "agent");
    assert_eq!(runs[2]["run"]["parent"]["id"], CHILD);
    assert_eq!(runs[2]["calls"], 1);
    assert_eq!(runs[2]["tokens"]["value"]["total"], 10000);
    assert_eq!(runs[2]["cache_write_split"]["value"]["five_minutes"], 1500);
    assert_eq!(runs[2]["cache_write_split"]["value"]["one_hour"], 2500);

    // The runs add up to the whole.
    for kind in KINDS {
        let sum: u64 = runs
            .iter()
            .map(|run| run["tokens"]["value"][kind].as_u64().expect("a count"))
            .sum();
        assert_eq!(Value::from(sum), tokens["value"][kind], "{kind}");
    }
    let calls: u64 = runs
        .iter()
        .map(|run| run["calls"].as_u64().expect("a count"))
        .sum();
    assert_eq!(Value::from(calls), report["calls"]);
}

#[test]
fn a_report_of_the_session_is_the_whole_report_and_of_another_session_is_empty() {
    let ledger = imported("report_session", "nested");
    let whole = report(&ledger, &[]);

    let of_session = report(&ledger, &["--session", NESTED_SESSION]);
    assert_eq!(of_session["session"], NESTED_SESSION);
    assert_eq!(of_session["calls"], whole["calls"]);
    assert_eq!(of_session["totals"], whole["totals"]);
    assert_eq!(of_session["runs"], whole["runs"]);

    let other = report(&ledger, &["--session", "no-such-session"]);
    assert_eq!(other["session"], "no-such-session");
    assert_eq!(other["calls"], 0);
    assert_eq!(other["totals"]["tokens"]["value"], Value::Null);
    assert_eq!(other["totals"]["tokens"]["counted"], 0);
    assert_eq!(other["runs"], Value::Array(Vec::new()));
}

const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";
const AGENT_A: &str = "a5555555555555555";
const AGENT_B: &str = "a6666666666666666";

#[test]
fn the_main_runs_of_two_sessions_are_two_runs_in_the_report_of_the_whole_ledger() {
    let ledger = imported("report_two_sessions", "two_sessions");
    let output = in_ledger(&ledger, true, &["report"]);
    // The entry of a run starts with its session.
    assert!(
        output.stdout.contains(r#""runs":[{"session":""#),
        "{}",
        output.stdout
    );
    let report = document(&output);

    assert_eq!(report["session"], Value::Null);
    assert_eq!(report["calls"], 5);
    assert_eq!(report["without_prompt"], 0);
    assert_eq!(report["totals"]["tokens"]["value"]["input"], 11111);
    assert_eq!(report["totals"]["tokens"]["value"]["total"], 111110);

    // By session, and within a session the main run first.
    let runs = report["runs"].as_array().expect("runs is a list");
    assert_eq!(runs.len(), 4);
    let sessions: Vec<&Value> = runs.iter().map(|run| &run["session"]).collect();
    assert_eq!(sessions, [SESSION_A, SESSION_A, SESSION_B, SESSION_B]);

    assert_eq!(runs[0]["run"]["kind"], "main");
    assert_eq!(runs[0]["calls"], 2);
    assert_eq!(runs[0]["tokens"]["value"]["input"], 11);
    assert_eq!(runs[0]["tokens"]["value"]["total"], 110);

    assert_eq!(runs[1]["run"]["kind"], "agent");
    assert_eq!(runs[1]["run"]["id"], AGENT_A);
    assert_eq!(runs[1]["run"]["parent"]["kind"], "main");
    assert_eq!(runs[1]["calls"], 1);
    assert_eq!(runs[1]["tokens"]["value"]["input"], 100);
    assert_eq!(runs[1]["tokens"]["value"]["total"], 1000);

    assert_eq!(runs[2]["run"]["kind"], "main");
    assert_eq!(runs[2]["calls"], 1);
    assert_eq!(runs[2]["tokens"]["value"]["input"], 1000);
    assert_eq!(runs[2]["tokens"]["value"]["total"], 10000);

    assert_eq!(runs[3]["run"]["kind"], "agent");
    assert_eq!(runs[3]["run"]["id"], AGENT_B);
    assert_eq!(runs[3]["calls"], 1);
    assert_eq!(runs[3]["tokens"]["value"]["input"], 10000);
    assert_eq!(runs[3]["tokens"]["value"]["total"], 100000);

    // The runs add up to the whole.
    for kind in KINDS {
        let sum: u64 = runs
            .iter()
            .map(|run| run["tokens"]["value"][kind].as_u64().expect("a count"))
            .sum();
        assert_eq!(
            Value::from(sum),
            report["totals"]["tokens"]["value"][kind],
            "{kind}"
        );
    }
    let calls: u64 = runs
        .iter()
        .map(|run| run["calls"].as_u64().expect("a count"))
        .sum();
    assert_eq!(Value::from(calls), report["calls"]);
}

#[test]
fn a_report_of_one_of_two_sessions_has_only_the_runs_of_that_session() {
    let ledger = imported("report_one_of_two", "two_sessions");
    let report = report(&ledger, &["--session", SESSION_A]);

    assert_eq!(report["session"], SESSION_A);
    assert_eq!(report["calls"], 3);
    let runs = report["runs"].as_array().expect("runs is a list");
    assert_eq!(runs.len(), 2);
    for run in runs {
        assert_eq!(run["session"], SESSION_A);
    }
    assert_eq!(runs[0]["run"]["kind"], "main");
    assert_eq!(runs[0]["calls"], 2);
    assert_eq!(runs[1]["run"]["id"], AGENT_A);
    // 110 of the main run and 1000 of the subagent.
    assert_eq!(report["totals"]["tokens"]["value"]["total"], 1110);
}

#[test]
fn the_text_of_a_report_of_two_sessions_names_the_session_of_each_run() {
    let ledger = imported("text_two_sessions", "two_sessions");
    let output = in_ledger(&ledger, false, &["report"]);
    assert_eq!(output.code, Some(0), "{}", output.stderr);
    let text = &output.stdout;
    let main_runs: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("run: main"))
        .collect();
    assert_eq!(
        main_runs,
        [
            format!("run: main (session {SESSION_A})"),
            format!("run: main (session {SESSION_B})"),
        ]
    );
    has_line(
        text,
        &format!("run: agent {AGENT_A}, started by main (session {SESSION_A})"),
    );
    has_line(
        text,
        &format!("run: agent {AGENT_B}, started by main (session {SESSION_B})"),
    );
}

#[test]
fn a_report_of_an_empty_ledger_succeeds_with_no_calls() {
    let ledger = fresh_dir("report_empty");
    let report = report(&ledger, &[]);
    assert_eq!(report["calls"], 0);
    assert_eq!(report["totals"]["tokens"]["value"], Value::Null);
    assert_eq!(report["totals"]["cache_write_split"]["value"], Value::Null);
    assert_eq!(report["totals"]["reported_cost"]["value"], Value::Null);
    assert_eq!(report["runs"], Value::Array(Vec::new()));
    assert_eq!(report["without_prompt"], 0);
    assert_eq!(report["unreadable_records"], 0);
}

#[test]
fn a_response_received_with_two_different_usages_is_one_call_with_a_finding() {
    let ledger = fresh_dir("report_differing");
    let path = fixture("differing");
    let import = document(&in_ledger(
        &ledger,
        true,
        &["import", path.to_str().expect("a text path")],
    ));
    assert_eq!(import["stored"], 1);
    assert_eq!(import["differing"], 1);

    let report = report(&ledger, &[]);
    assert_eq!(report["calls"], 1);
    assert_eq!(report["findings"]["differing_received"], 1);
    assert_eq!(report["findings"]["tokens_differ"], 0);
    // The call keeps the usage received first.
    assert_eq!(report["totals"]["tokens"]["value"]["input"], 10);
    assert_eq!(report["totals"]["tokens"]["value"]["output"], 20);
    assert_eq!(report["totals"]["tokens"]["value"]["cache_read"], 30);
    assert_eq!(report["totals"]["tokens"]["value"]["cache_write"], 40);
    assert_eq!(report["totals"]["tokens"]["value"]["total"], 100);
    // The run carries the findings of its own calls.
    let runs = report["runs"].as_array().expect("runs is a list");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["run"]["kind"], "main");
    assert_eq!(runs[0]["findings"]["differing_received"], 1);
    assert_eq!(runs[0]["findings"]["tokens_differ"], 0);
    assert_eq!(runs[0]["findings"]["fields_differ"], 0);
}

#[test]
fn calls_whose_prompt_id_cannot_be_reached_are_counted_without_prompt() {
    let ledger = fresh_dir("report_prompts");
    let path = fixture("prompts");
    let import = document(&in_ledger(
        &ledger,
        true,
        &["import", path.to_str().expect("a text path")],
    ));
    assert_eq!(import["stored"], 6);
    // An unknown parent and a chain that loops: two calls.
    assert_eq!(import["without_prompt"], 2);

    let report = report(&ledger, &[]);
    assert_eq!(report["calls"], 6);
    assert_eq!(report["without_prompt"], 2);
    // Calls 1 to 5 ran in the main run and call 6 in the subagent.
    assert_eq!(report["totals"]["tokens"]["value"]["input"], 21);
    assert_eq!(report["totals"]["tokens"]["value"]["total"], 84);
    // These records carry no split: it is absent for all six, never zero-added.
    assert_eq!(report["totals"]["cache_write_split"]["value"], Value::Null);
    assert_eq!(report["totals"]["cache_write_split"]["counted"], 0);
    assert_eq!(report["totals"]["cache_write_split"]["absent"], 6);
    let runs = report["runs"].as_array().expect("runs is a list");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["run"]["kind"], "main");
    assert_eq!(runs[0]["calls"], 5);
    assert_eq!(runs[1]["run"]["id"], "a2222222222222222");
    assert_eq!(runs[1]["calls"], 1);
}

// ---- text -------------------------------------------------------------------

fn has_line(text: &str, line: &str) {
    assert!(
        text.lines().any(|candidate| candidate == line),
        "no line {line:?} in\n{text}"
    );
}

#[test]
fn the_text_output_has_labelled_lines_and_no_json() {
    let ledger = fresh_dir("text");
    let path = fixture("nested");
    let import = in_ledger(
        &ledger,
        false,
        &["import", path.to_str().expect("a text path")],
    );
    assert_eq!(import.code, Some(0), "{}", import.stderr);
    assert_eq!(import.stderr, "");
    assert!(!import.stdout.contains('{'), "{}", import.stdout);
    has_line(
        &import.stdout,
        &format!("ledger: {} (from argument)", ledger.display()),
    );
    has_line(&import.stdout, "stored: 4");
    has_line(&import.stdout, "already there: 0");
    has_line(&import.stdout, "differing: 0");
    has_line(&import.stdout, "unreadable inputs met: 0");
    has_line(&import.stdout, "unreadable records in the ledger: 0");
    has_line(&import.stdout, "calls without a prompt id: 0");
    has_line(
        &import.stdout,
        "lines not about a call: 3 of other kinds, 0 without a call key, 0 repeated",
    );

    let report = in_ledger(&ledger, false, &["report"]);
    assert_eq!(report.code, Some(0), "{}", report.stderr);
    assert_eq!(report.stderr, "");
    assert!(!report.stdout.contains('{'), "{}", report.stdout);
    let text = &report.stdout;
    has_line(
        text,
        &format!("ledger: {} (from argument)", ledger.display()),
    );
    has_line(text, "session: all");
    has_line(text, "calls: 4");
    has_line(text, "tokens input: 1111");
    has_line(text, "tokens output: 2222");
    has_line(text, "tokens cache read: 3333");
    has_line(text, "tokens cache write: 4444");
    has_line(text, "tokens total: 11110 (4 calls counted, 0 not counted)");
    has_line(
        text,
        "cache write split: 5 minutes 1667, 1 hour 2777 (4 calls counted, 0 not counted)",
    );
    has_line(
        text,
        "reported cost: none counted (0 calls counted, 4 not counted)",
    );
    has_line(text, "computed cost: not computed (no price table)");
    has_line(text, &format!("notice: {NOTICE}"));
    has_line(text, "findings: no findings");
    has_line(text, "calls without a prompt id: 0");
    has_line(text, "unreadable records: 0");
    has_line(text, &format!("run: main (session {NESTED_SESSION})"));
    has_line(
        text,
        &format!("run: agent {CHILD}, started by main (session {NESTED_SESSION})"),
    );
    has_line(
        text,
        &format!("run: agent {GRANDCHILD}, started by agent {CHILD} (session {NESTED_SESSION})"),
    );
    has_line(
        text,
        "  tokens total: 10000 (1 call counted, 0 not counted)",
    );
}

// ---- where the ledger lives -------------------------------------------------

#[test]
fn the_environment_variable_names_the_ledger_and_the_argument_beats_it() {
    let from_environment = fresh_dir("location_environment");
    let from_argument = fresh_dir("location_argument");
    let path = fixture("dedupe");
    let path = path.to_str().expect("a text path");

    let by_environment = tokenprobe(
        &["--json", "import", path],
        &[("TOKENPROBE_LEDGER", from_environment.as_path())],
    );
    let by_environment = document(&by_environment);
    assert_eq!(by_environment["ledger"]["from"], "environment");
    assert_eq!(
        by_environment["ledger"]["path"],
        from_environment.to_str().expect("a text path")
    );
    assert_eq!(by_environment["stored"], 1);

    // The same variable, and the argument too: the argument wins.
    let by_argument = tokenprobe(
        &[
            "--ledger",
            from_argument.to_str().expect("a text path"),
            "--json",
            "import",
            path,
        ],
        &[("TOKENPROBE_LEDGER", from_environment.as_path())],
    );
    let by_argument = document(&by_argument);
    assert_eq!(by_argument["ledger"]["from"], "argument");
    assert_eq!(
        by_argument["ledger"]["path"],
        from_argument.to_str().expect("a text path")
    );
    // It went to the argument's ledger, which was empty.
    assert_eq!(by_argument["stored"], 1);

    // A report with the variable alone reads the first ledger.
    let report = tokenprobe(
        &["--json", "report"],
        &[("TOKENPROBE_LEDGER", from_environment.as_path())],
    );
    let report = document(&report);
    assert_eq!(report["ledger"]["from"], "environment");
    assert_eq!(report["calls"], 1);
}

#[test]
fn with_no_location_at_all_the_command_refuses_and_names_the_argument() {
    let run = tokenprobe(&["report"], &[]);
    let line = failure(&run);
    assert!(line.contains("--ledger"), "{line}");
}

// ---- errors -----------------------------------------------------------------

#[test]
fn importing_a_path_that_does_not_exist_is_exit_2_with_one_line_on_standard_error() {
    let ledger = fresh_dir("error_missing_path");
    let missing = ledger.join("no-such-transcript.jsonl");
    for json in [false, true] {
        let run = in_ledger(
            &ledger,
            json,
            &["import", missing.to_str().expect("a text path")],
        );
        let line = failure(&run);
        assert!(line.contains("no-such-transcript.jsonl"), "{line}");
    }
}

#[test]
fn a_stray_file_in_the_ledger_is_exit_2_and_named() {
    // An import creates the ledger's layout; the stray file is added to it.
    let ledger = imported("error_stray_file", "dedupe");
    fs::write(
        ledger
            .join("facts")
            .join("v1")
            .join("event")
            .join("notes.txt"),
        b"hello",
    )
    .expect("the stray file is written");

    for json in [false, true] {
        let run = in_ledger(&ledger, json, &["report"]);
        let line = failure(&run);
        assert!(line.contains("notes.txt"), "{line}");
        assert!(line.contains("cannot be read"), "{line}");
    }
}

#[test]
fn no_command_is_a_usage_error_with_exit_2() {
    let run = tokenprobe(&[], &[]);
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("Usage"), "{}", run.stderr);
}

#[test]
fn an_unknown_option_is_a_usage_error_with_exit_2() {
    let run = tokenprobe(&["report", "--no-such-option"], &[]);
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("--no-such-option"), "{}", run.stderr);
}

#[test]
fn an_empty_session_id_is_refused_with_exit_2() {
    let ledger = fresh_dir("error_empty_session");
    let run = in_ledger(&ledger, true, &["report", "--session", ""]);
    let line = failure(&run);
    assert!(line.contains("--session"), "{line}");
}

#[test]
fn a_report_of_a_directory_that_does_not_exist_is_exit_2_and_creates_nothing() {
    let parent = fresh_dir("error_no_ledger");
    let ledger = parent.join("absent");
    for json in [false, true] {
        let run = in_ledger(&ledger, json, &["report"]);
        let line = failure(&run);
        assert!(line.contains("no ledger"), "{line}");
        assert!(line.contains("import"), "{line}");
        assert!(line.contains("absent"), "{line}");
        assert!(!ledger.exists(), "{} was created", ledger.display());
    }
    // An import creates it, and then a report of it succeeds.
    let path = fixture("dedupe");
    document(&in_ledger(
        &ledger,
        true,
        &["import", path.to_str().expect("a text path")],
    ));
    assert!(ledger.is_dir());
    assert_eq!(report(&ledger, &["--session", "x"])["calls"], 0);
}

#[test]
fn a_relative_ledger_is_used_as_given_from_the_working_directory() {
    let directory = fresh_dir("relative_ledger");
    let path = fixture("dedupe");
    let path = path.to_str().expect("a text path");

    let import = tokenprobe_in(
        Some(&directory),
        &["--ledger", "rel-ledger", "--json", "import", path],
        &[],
    );
    let import = document(&import);
    assert_eq!(import["ledger"]["path"], "rel-ledger");
    assert_eq!(import["ledger"]["from"], "argument");
    assert_eq!(import["stored"], 1);
    assert!(directory.join("rel-ledger").join("facts").is_dir());

    let report = tokenprobe_in(
        Some(&directory),
        &["--ledger", "rel-ledger", "--json", "report"],
        &[],
    );
    assert_eq!(document(&report)["calls"], 1);
}

#[test]
fn an_empty_environment_variable_is_unset() {
    let run = tokenprobe(&["report"], &[("TOKENPROBE_LEDGER", Path::new(""))]);
    let line = failure(&run);
    assert!(line.contains("--ledger"), "{line}");
}

#[test]
fn help_and_version_succeed_with_text_on_standard_output() {
    let help = tokenprobe(&["--help"], &[]);
    assert_eq!(help.code, Some(0));
    assert_eq!(help.stderr, "");
    assert!(help.stdout.contains("Usage"), "{}", help.stdout);
    assert!(help.stdout.contains("import"), "{}", help.stdout);
    assert!(help.stdout.contains("report"), "{}", help.stdout);

    let version = tokenprobe(&["--version"], &[]);
    assert_eq!(version.code, Some(0));
    assert_eq!(version.stderr, "");
    assert_eq!(
        version.stdout,
        format!("tokenprobe {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn a_figure_that_counted_nothing_is_null_and_the_member_stays() {
    // The nested fixture carries no cost at all, in the totals and in each run.
    let ledger = imported("null_cost", "nested");
    let nested = report(&ledger, &[]);
    assert_eq!(nested["totals"]["reported_cost"]["value"], Value::Null);
    assert_eq!(nested["totals"]["reported_cost"]["absent"], 4);
    for run in nested["runs"].as_array().expect("runs is a list") {
        assert_eq!(run["reported_cost"]["value"], Value::Null);
        assert_eq!(run["reported_cost"]["counted"], 0);
    }

    // The prompts fixture carries no cache write split.
    let ledger = imported("null_split", "prompts");
    let prompts = report(&ledger, &[]);
    assert_eq!(prompts["totals"]["cache_write_split"]["value"], Value::Null);
    for run in prompts["runs"].as_array().expect("runs is a list") {
        assert_eq!(run["cache_write_split"]["value"], Value::Null);
    }
    assert_ne!(prompts["totals"]["tokens"]["value"], Value::Null);
}
