//! The `tokenprobe` command, run as a program over the core's synthetic
//! fixtures (made-up data; see their README), each test with a ledger
//! directory of its own under the target directory.
#![cfg(feature = "cli")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use tokenprobe::app::hook::HookOutcome;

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
    assert_eq!(first["incomplete_lines"], 0);
    assert_eq!(first["files_gone"], 0);
    // The import counts facts; the report counts calls (`without_prompt`).
    assert_eq!(first["facts_without_prompt"], 0);
    assert!(first.get("without_prompt").is_none(), "{first}");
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
        "copied",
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
    // A directory with nothing in it is not a ledger; opening it to write
    // makes one.
    tokenprobe::infra::ledger::open(&ledger).expect("the ledger is made");
    let report = report(&ledger, &[]);
    assert_eq!(report["calls"], 0);
    assert_eq!(report["damaged_files"]["count"], 0);
    assert_eq!(report["totals"]["tokens"]["value"], Value::Null);
    assert_eq!(report["totals"]["cache_write_split"]["value"], Value::Null);
    assert_eq!(report["totals"]["reported_cost"]["value"], Value::Null);
    assert_eq!(report["runs"], Value::Array(Vec::new()));
    assert_eq!(report["without_prompt"], 0);
    assert_eq!(report["unreadable_records"], 0);
}

#[test]
fn a_fact_file_that_cannot_be_read_is_a_damaged_file_beside_the_figures() {
    let ledger = imported("report_damaged", "nested");
    let mut pending = vec![ledger.join("facts")];
    let mut damaged = None;
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if damaged.is_none() {
                fs::write(&path, "{").expect("damaged");
                damaged = Some(path);
            }
        }
    }
    assert!(damaged.is_some());

    // The fact the file held is not counted; the report goes on and names the
    // file with its reason, beside the count of unreadable records.
    let report = report(&ledger, &[]);
    assert_eq!(report["calls"], 3);
    assert_eq!(report["unreadable_records"], 0);
    assert_eq!(report["damaged_files"]["count"], 1);
    let files = report["damaged_files"]["files"].as_array().expect("a list");
    assert_eq!(files.len(), 1);
    let path = files[0]["path"].as_str().expect("a path");
    assert!(path.starts_with("facts/"), "{path}");
    assert!(
        files[0]["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty())
    );

    let text = in_ledger(&ledger, false, &["report"]);
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    has_line(&text.stdout, "unreadable records: 0");
    has_line(&text.stdout, "damaged files: 1");
    assert!(
        text.stdout
            .lines()
            .any(|line| line.starts_with("  facts/") && line.contains(": ")),
        "{}",
        text.stdout
    );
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
    assert_eq!(import["facts_without_prompt"], 2);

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
    has_line(
        &import.stdout,
        "last lines without a line break, left for a later import: 0",
    );
    has_line(&import.stdout, "files gone before they were read: 0");
    has_line(&import.stdout, "facts without a prompt id: 0");
    has_line(
        &import.stdout,
        "lines not about a call: 3 of other kinds, 0 without a call key, 0 error responses, 0 repeated",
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
    has_line(text, "damaged files: 0");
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
fn a_report_of_a_directory_that_is_not_a_ledger_is_exit_2_and_creates_nothing() {
    let parent = fresh_dir("error_no_ledger");
    let ledger = parent.join("absent");
    let empty = parent.join("empty");
    fs::create_dir(&empty).expect("a directory");
    for json in [false, true] {
        let run = in_ledger(&ledger, json, &["report"]);
        let line = failure(&run);
        assert!(line.contains("is not a ledger"), "{line}");
        assert!(line.contains("import"), "{line}");
        assert!(line.contains("absent"), "{line}");
        assert!(!ledger.exists(), "{} was created", ledger.display());
        // A directory that is there and holds nothing is not a ledger either,
        // and a reading command lays nothing out in it.
        let run = in_ledger(&empty, json, &["report"]);
        let line = failure(&run);
        assert!(line.contains("is not a ledger"), "{line}");
        assert!(line.contains("empty"), "{line}");
        assert_eq!(fs::read_dir(&empty).expect("a directory").count(), 0);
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

// ---- report --prices --------------------------------------------------------

/// The made-up price table `name` of the core's fixtures (see their README, which
/// works the costs below out by hand).
fn prices_fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/prices"
    ))
    .join(name)
}

/// The path as text.
fn text_of(path: &Path) -> &str {
    path.to_str().expect("a text path")
}

/// The SHA-256 of the table's file as 64 lowercase hexadecimal digits, as the
/// core read it.
fn digest_of(table: &Path) -> String {
    let table = tokenprobe::infra::prices::read(table).expect("a table");
    table
        .reference()
        .digest()
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The six members that count the calls left out, by reason, in the order the
/// reasons are tried.
const UNPRICED: [&str; 6] = [
    "tokens_absent",
    "time_absent",
    "model_not_in_table",
    "not_in_effect",
    "split_absent",
    "split_mismatch",
];

/// The `unpriced` object as the numbers of `UNPRICED`, in that order. A parsed
/// object does not keep the order of its members, so only the set of members is
/// checked here; the order they are written in is `members_in_order`'s.
fn unpriced_of(computed: &Value) -> [u64; 6] {
    let object = computed["unpriced"].as_object().expect("an object");
    assert_eq!(object.len(), UNPRICED.len());
    UNPRICED.map(|name| object[name].as_u64().expect("a count"))
}

/// Every `unpriced` object in the output text writes its six members in the
/// order the reasons are tried.
fn members_in_order(stdout: &str) -> usize {
    let mut objects = 0;
    for part in stdout.split(r#""unpriced":{"#).skip(1) {
        let object = &part[..part.find('}').expect("the object ends")];
        let positions: Vec<usize> = UNPRICED
            .iter()
            .map(|name| object.find(&format!("\"{name}\":")).expect(name))
            .collect();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "{object}"
        );
        objects += 1;
    }
    objects
}

/// A table written for the test `name`, from `content`.
fn written_table(name: &str, content: &str) -> PathBuf {
    let path = fresh_dir(name).join("prices.json");
    fs::write(&path, content).expect("the table is written");
    path
}

/// The example table of the core's fixtures, with `from` changed to `to`.
fn changed_table(name: &str, from: &str, to: &str) -> PathBuf {
    let original = fs::read_to_string(prices_fixture("example-2026-12.json")).expect("readable");
    assert!(original.contains(from), "{from:?} is not in the table");
    written_table(name, &original.replacen(from, to, 1))
}

#[test]
fn a_report_with_a_price_table_has_a_computed_cost_with_its_table_in_the_totals_and_each_run() {
    let ledger = imported("prices_nested", "nested");
    let table = prices_fixture("example-2026-12.json");
    let sha256 = digest_of(&table);
    let output = in_ledger(&ledger, true, &["report", "--prices", text_of(&table)]);
    let report = document(&output);

    assert_eq!(report["v"], 1);
    // `cost.computed` says the state and nothing more: no reason, no table.
    assert_eq!(
        report["cost"]["computed"],
        serde_json::json!({"state": "computed"})
    );
    assert_eq!(report["cost"]["notice"], NOTICE);

    let expected_table = serde_json::json!({
        "version": "example-2026-12",
        "date": "2026-12-01",
        "currency": "usd",
        "sha256": sha256,
    });
    assert_eq!(sha256.len(), 64);
    assert!(
        sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    );

    // The whole report: 22.5 + 470 + 4700 + 47000 millionths.
    let all = &report["totals"]["computed_cost"];
    assert_eq!(all["table"], expected_table);
    assert_eq!(
        all["value"],
        serde_json::json!({"currency": "usd", "amount": "0.0521925"})
    );
    assert_eq!(all["counted"], 4);
    assert_eq!(all["absent"], 0);
    assert_eq!(unpriced_of(all), [0; 6]);

    // Each run carries its own, with its own table.
    let runs = report["runs"].as_array().expect("runs is a list");
    assert_eq!(runs.len(), 3);
    for (run, (amount, calls)) in runs
        .iter()
        .zip([("0.0000225", 1), ("0.00517", 2), ("0.047", 1)])
    {
        let computed = &run["computed_cost"];
        assert_eq!(computed["table"], expected_table);
        assert_eq!(computed["value"]["amount"], amount);
        assert_eq!(computed["value"]["currency"], "usd");
        assert_eq!(computed["counted"], calls);
        assert_eq!(computed["absent"], 0);
        assert_eq!(unpriced_of(computed), [0; 6]);
    }

    // The reasons are written in the order they are tried, in all four objects.
    assert_eq!(members_in_order(&output.stdout), 4);
    // Written after the three figures of a scope, and in a run before its findings.
    assert_eq!(
        output
            .stdout
            .matches(r#""computed_cost":{"table":"#)
            .count(),
        4,
        "{}",
        output.stdout
    );
    let first_run = &output.stdout[output.stdout.find(r#""runs":["#).expect("runs")..];
    let computed_at = first_run
        .find(r#""computed_cost""#)
        .expect("a computed cost");
    assert!(first_run.find(r#""reported_cost""#).expect("reported") < computed_at);
    assert!(computed_at < first_run.find(r#""findings""#).expect("findings"));
}

#[test]
fn the_computed_cost_does_not_change_anything_else_of_the_report() {
    let ledger = imported("prices_unchanged", "nested");
    let table = prices_fixture("example-2026-12.json");
    let plain_output = in_ledger(&ledger, true, &["report"]);
    // Without a table nothing of a computed cost is written.
    assert!(!plain_output.stdout.contains("computed_cost"));
    assert!(plain_output.stdout.contains(concat!(
        r#""cost":{"computed":{"state":"not_computed","reason":"no price table"},"#,
        r#""notice":"Neither the reported cost nor a computed cost is a bill."}}"#
    )));
    let plain = document(&plain_output);

    let mut priced = report(&ledger, &["--prices", text_of(&table)]);
    priced["totals"]
        .as_object_mut()
        .expect("an object")
        .remove("computed_cost");
    for run in priced["runs"].as_array_mut().expect("runs is a list") {
        run.as_object_mut()
            .expect("an object")
            .remove("computed_cost");
    }
    priced["cost"]["computed"] =
        serde_json::json!({"state": "not_computed", "reason": "no price table"});
    assert_eq!(priced, plain);
}

#[test]
fn the_text_of_a_report_with_a_price_table_names_the_table_once() {
    let ledger = imported("prices_text", "nested");
    let table = prices_fixture("example-2026-12.json");
    let sha256 = digest_of(&table);
    let output = in_ledger(&ledger, false, &["report", "--prices", text_of(&table)]);
    assert_eq!(output.code, Some(0), "{}", output.stderr);
    assert_eq!(output.stderr, "");
    let text = &output.stdout;

    has_line(
        text,
        "reported cost: none counted (0 calls counted, 4 not counted)",
    );
    has_line(
        text,
        "computed cost: 0.0521925 usd (4 calls counted, 0 not counted)",
    );
    has_line(
        text,
        &format!("price table: example-2026-12 of 2026-12-01, usd, sha256 {sha256}"),
    );
    assert!(!text.contains("not computed"), "{text}");
    has_line(text, &format!("notice: {NOTICE}"));
    // Each run has its own line, and none repeats the table.
    has_line(
        text,
        "  computed cost: 0.0000225 usd (1 call counted, 0 not counted)",
    );
    has_line(
        text,
        "  computed cost: 0.00517 usd (2 calls counted, 0 not counted)",
    );
    has_line(
        text,
        "  computed cost: 0.047 usd (1 call counted, 0 not counted)",
    );
    assert_eq!(
        text.lines()
            .filter(|line| line.contains("price table:"))
            .count(),
        1
    );
    assert_eq!(text.matches(&sha256).count(), 1);
    // The line comes after the reported cost and before the notice.
    let lines: Vec<&str> = text.lines().collect();
    let position = |wanted: &str| {
        lines
            .iter()
            .position(|line| line.starts_with(wanted))
            .expect(wanted)
    };
    assert!(position("reported cost:") < position("computed cost:"));
    assert!(position("computed cost:") < position("price table:"));
    assert!(position("price table:") < position("notice:"));
}

#[test]
fn a_report_of_one_session_with_a_price_table_has_the_costs_of_that_session() {
    let ledger = imported("prices_session", "two_sessions");
    let table = prices_fixture("example-2026-12.json");
    let whole = report(&ledger, &["--prices", text_of(&table)]);
    let one = report(
        &ledger,
        &["--session", SESSION_A, "--prices", text_of(&table)],
    );
    let other = report(
        &ledger,
        &["--session", "no-such-session", "--prices", text_of(&table)],
    );
    assert_eq!(whole["calls"], 5);
    assert_eq!(one["calls"], 3);
    // The runs of the session are the runs of the whole report that belong to it.
    let whole_runs = whole["runs"].as_array().expect("runs is a list");
    assert_eq!(&one["runs"], &Value::from(whole_runs[..2].to_vec()));
    // A session with no call has a computed cost of no call, still with the table.
    let none = &other["totals"]["computed_cost"];
    assert_eq!(other["calls"], 0);
    assert_eq!(none["value"], Value::Null);
    assert_eq!(none["counted"], 0);
    assert_eq!(none["absent"], 0);
    assert_eq!(none["table"], whole["totals"]["computed_cost"]["table"]);
    assert_eq!(other["runs"], Value::Array(Vec::new()));
    assert_eq!(other["cost"]["computed"]["state"], "computed");
}

#[test]
fn the_runs_computed_costs_add_up_to_the_whole_in_every_case() {
    // Four sessions' worth of runs, priced and partly not: the amounts add up
    // exactly, and so do the calls counted, those left out and the reasons.
    for (name, case) in [
        ("sum_nested", "nested"),
        ("sum_two_sessions", "two_sessions"),
        ("sum_split", "split"),
        ("sum_prompts", "prompts"),
    ] {
        let ledger = imported(name, case);
        let table = prices_fixture("example-2026-12.json");
        let report = report(&ledger, &["--prices", text_of(&table)]);
        let all = &report["totals"]["computed_cost"];
        let runs = report["runs"].as_array().expect("runs is a list");
        for key in ["counted", "absent"] {
            let sum: u64 = runs
                .iter()
                .map(|run| run["computed_cost"][key].as_u64().expect("a count"))
                .sum();
            assert_eq!(Value::from(sum), all[key], "{case} {key}");
        }
        let mut by_reason = [0u64; 6];
        for run in runs {
            for (sum, number) in by_reason.iter_mut().zip(unpriced_of(&run["computed_cost"])) {
                *sum += number;
            }
        }
        assert_eq!(by_reason, unpriced_of(all), "{case}");
        // The calls left out are the sum of the reasons, in each scope.
        for scope in runs.iter().map(|run| &run["computed_cost"]).chain([all]) {
            let reasons: u64 = unpriced_of(scope).iter().sum();
            assert_eq!(Value::from(reasons), scope["absent"], "{case}");
        }
        // The amounts, as the decimals they are, add up to the whole.
        let amount = |scope: &Value| -> u128 {
            // Every amount of these fixtures has at most 9 digits after the
            // point, so it is a whole number of nanounits.
            match scope["value"]["amount"].as_str() {
                None => 0,
                Some(text) => {
                    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
                    // Past 9 digits the padding below would give a wrong number.
                    assert!(fraction.len() <= 9, "{text}");
                    format!("{whole}{fraction:0<9}").parse().expect("digits")
                }
            }
        };
        let sum: u128 = runs.iter().map(|run| amount(&run["computed_cost"])).sum();
        assert_eq!(sum, amount(all), "{case}");
    }
}

#[test]
fn calls_that_cannot_be_priced_are_counted_and_named_by_reason_and_cost_nothing() {
    // `split`: a call priced, a call with cache writes and no split to price them
    // by (the two lifetimes cost differently), and a call with no time.
    let ledger = imported("prices_split", "split");
    let table = prices_fixture("example-2026-12.json");
    let report = report(&ledger, &["--prices", text_of(&table)]);
    let all = &report["totals"]["computed_cost"];
    assert_eq!(
        all["value"],
        serde_json::json!({"currency": "usd", "amount": "0.000353"})
    );
    assert_eq!(all["counted"], 1);
    assert_eq!(all["absent"], 2);
    assert_eq!(unpriced_of(all), [0, 1, 0, 0, 1, 0]);

    let text = in_ledger(&ledger, false, &["report", "--prices", text_of(&table)]);
    has_line(
        &text.stdout,
        "computed cost: 0.000353 usd (1 call counted, 2 not counted: time absent 1, cache write split absent 1)",
    );

    // A table with no entry for the model: no call is priced, none costs 0.
    let table = prices_fixture("example-other-models.json");
    let ledger = imported("prices_other_models", "nested");
    let other = report_of(&ledger, &table);
    let all = &other["totals"]["computed_cost"];
    assert_eq!(all["value"], Value::Null);
    assert_eq!(all["counted"], 0);
    assert_eq!(all["absent"], 4);
    assert_eq!(unpriced_of(all), [0, 0, 4, 0, 0, 0]);
    for run in other["runs"].as_array().expect("runs is a list") {
        assert_eq!(run["computed_cost"]["value"], Value::Null);
        assert_eq!(run["computed_cost"]["counted"], 0);
    }
    let text = in_ledger(&ledger, false, &["report", "--prices", text_of(&table)]);
    has_line(
        &text.stdout,
        "computed cost: none counted (0 calls counted, 4 not counted: model not in table 4)",
    );

    // A table whose prices for the model ended before the calls.
    let table = prices_fixture("example-ended.json");
    let ended = report_of(&ledger, &table);
    let all = &ended["totals"]["computed_cost"];
    assert_eq!(all["value"], Value::Null);
    assert_eq!(all["absent"], 4);
    assert_eq!(unpriced_of(all), [0, 0, 0, 4, 0, 0]);
    // Another table is another reference.
    assert_eq!(all["table"]["version"], "example-ended");
    assert_ne!(
        all["table"]["sha256"],
        other["totals"]["computed_cost"]["table"]["sha256"]
    );
}

/// The JSON report of `ledger` computed with the table at `table`.
fn report_of(ledger: &Path, table: &Path) -> Value {
    report(ledger, &["--prices", text_of(table)])
}

#[test]
fn a_report_of_an_empty_ledger_with_a_price_table_has_a_computed_cost_of_no_call() {
    let ledger = fresh_dir("prices_empty");
    tokenprobe::infra::ledger::open(&ledger).expect("the ledger is made");
    let table = prices_fixture("example-2026-12.json");
    let report = report_of(&ledger, &table);
    assert_eq!(report["calls"], 0);
    let all = &report["totals"]["computed_cost"];
    assert_eq!(all["value"], Value::Null);
    assert_eq!(
        (&all["counted"], &all["absent"]),
        (&Value::from(0), &Value::from(0))
    );
    assert_eq!(all["table"]["version"], "example-2026-12");
    assert_eq!(report["runs"], Value::Array(Vec::new()));
}

// ---- report --prices: a table that cannot be used ----------------------------

/// A report with `table` is refused: exit 2, nothing on standard output, one line
/// on standard error that names the table's file. Returns the line.
fn refused_table(ledger: &Path, table: &Path) -> String {
    let mut lines = Vec::new();
    for json in [false, true] {
        let run = in_ledger(ledger, json, &["report", "--prices", text_of(table)]);
        let line = failure(&run).to_owned();
        assert!(
            line.contains("prices.json") || line.contains("no-such"),
            "{line}"
        );
        lines.push(line);
    }
    // The error is the same whichever output was asked for.
    assert_eq!(lines[0], lines[1]);
    lines.remove(0)
}

#[test]
fn a_price_table_that_does_not_exist_is_exit_2_and_names_the_file() {
    let ledger = imported("prices_missing", "dedupe");
    let missing = fresh_dir("prices_missing_table").join("no-such-table.json");
    let line = refused_table(&ledger, &missing);
    assert!(line.starts_with("tokenprobe: the price table "), "{line}");
    assert!(line.contains("no-such-table.json cannot be read"), "{line}");
}

#[test]
fn a_price_table_with_a_wrong_member_is_exit_2_and_names_the_member_and_the_entry() {
    let ledger = imported("prices_wrong", "dedupe");
    // A price written as a number, in the third entry.
    let table = changed_table("prices_a_number", r#""input": "1.25""#, r#""input": 1.25"#);
    let line = refused_table(&ledger, &table);
    assert!(line.contains("`prices[2].input`"), "{line}");
    assert!(line.contains("is not a price"), "{line}");

    // A price with a sign.
    let table = changed_table("prices_negative", r#""output": "5""#, r#""output": "-5""#);
    let line = refused_table(&ledger, &table);
    assert!(line.contains("`prices[2].output`"), "{line}");

    // A price with more digits after the point than a price may have.
    let table = changed_table(
        "prices_digits",
        r#""cache_read": "0.5""#,
        r#""cache_read": "0.123456789012345678901""#,
    );
    let line = refused_table(&ledger, &table);
    assert!(line.contains("`prices[0].cache_read`"), "{line}");
    assert!(line.contains("at most 20 digits"), "{line}");

    // A time that is not in UTC.
    let table = changed_table(
        "prices_time",
        r#""from": "2026-01-01T00:00:00Z""#,
        r#""from": "2026-01-01T00:00:00+09:00""#,
    );
    let line = refused_table(&ledger, &table);
    assert!(line.contains("`prices[0].from`"), "{line}");

    // A date the calendar does not have.
    let table = changed_table(
        "prices_date",
        r#""date": "2026-12-01""#,
        r#""date": "2026-02-30""#,
    );
    let line = refused_table(&ledger, &table);
    assert!(line.contains("`date`"), "{line}");
}

#[test]
fn a_price_table_of_the_wrong_form_is_exit_2() {
    let ledger = imported("prices_form", "dedupe");
    let cases = [
        // A member the format does not know.
        changed_table("prices_unknown", r#""unit":"#, r#""extra": 1, "unit":"#),
        // Another version of the format.
        changed_table("prices_v2", r#""v": 1"#, r#""v": 2"#),
        // Another unit, and another currency.
        changed_table("prices_unit", r#""per_million_tokens""#, r#""per_token""#),
        changed_table("prices_currency", r#""usd""#, r#""eur""#),
        // Not JSON, and no entry.
        written_table("prices_not_json", "prices: [1, 2]"),
        written_table(
            "prices_no_entry",
            r#"{"v":1,"version":"x","date":"2026-12-01","currency":"usd","unit":"per_million_tokens","prices":[]}"#,
        ),
    ];
    for table in &cases {
        let line = refused_table(&ledger, table);
        assert!(line.starts_with("tokenprobe: "), "{line}");
    }
}

#[test]
fn two_entries_of_one_model_in_effect_at_once_are_exit_2_and_name_the_model() {
    let ledger = imported("prices_overlap", "dedupe");
    // The later period of model-a starts a nanosecond before the first ends.
    let table = changed_table(
        "prices_overlap_table",
        r#""from": "2026-12-02T04:00:03Z""#,
        r#""from": "2026-12-02T04:00:02.999999999Z""#,
    );
    let line = refused_table(&ledger, &table);
    assert!(line.contains("do not make a table"), "{line}");
    assert!(line.contains("model-a"), "{line}");
    assert!(line.contains("entries 0 and 1"), "{line}");

    // A period that does not start before it ends.
    let table = changed_table(
        "prices_empty_period",
        r#""until": "2026-12-02T04:00:03Z""#,
        r#""until": "2026-01-01T00:00:00Z""#,
    );
    let line = refused_table(&ledger, &table);
    assert!(line.contains("`prices[0]`"), "{line}");
    assert!(line.contains("is not a period"), "{line}");
}

#[test]
fn a_report_that_is_refused_for_its_table_prints_nothing_of_the_report() {
    // The ledger has calls; a table that is wrong gives no partial report.
    let ledger = imported("prices_nothing", "nested");
    let table = changed_table("prices_nothing_table", r#""v": 1"#, r#""v": 2"#);
    for json in [false, true] {
        let run = in_ledger(&ledger, json, &["report", "--prices", text_of(&table)]);
        failure(&run);
    }
}

#[test]
fn reconcile_takes_no_price_table() {
    let ledger = imported("prices_reconcile", "dedupe");
    let table = prices_fixture("example-2026-12.json");
    let run = in_ledger(&ledger, true, &["reconcile", "--prices", text_of(&table)]);
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("--prices"), "{}", run.stderr);
}

#[test]
fn a_price_table_in_a_directory_that_does_not_exist_creates_no_ledger() {
    let parent = fresh_dir("prices_no_ledger");
    let ledger = parent.join("absent");
    let table = prices_fixture("example-2026-12.json");
    let run = in_ledger(&ledger, true, &["report", "--prices", text_of(&table)]);
    let line = failure(&run);
    assert!(line.contains("is not a ledger"), "{line}");
    assert!(!ledger.exists());
}

// ---- report: the bytes it writes, pinned -------------------------------------

/// The text of `report --prices` over the whole of the fixture `two_prompts`, and
/// its JSON, as they are written before `report` takes `--by`. They were written
/// by hand from the records and the events of the fixture and the price table
/// `example-2026-12.json`, never made with the program, and a change of one byte
/// of what `report` writes moves them. The path of the ledger, which is not the
/// same in every run, is `<LEDGER>` in them.
const REPORT_TWO_PROMPTS_TEXT: &str = include_str!("golden/report-two-prompts.txt");
const REPORT_TWO_PROMPTS_JSON: &str = include_str!("golden/report-two-prompts-v1.json");

/// What stands in the goldens where the program writes the path of the ledger.
const LEDGER_PLACEHOLDER: &str = "<LEDGER>";

/// The body of the events of the fixture `two_prompts`.
fn two_prompts_events() -> String {
    fs::read_to_string(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code_events/two_prompts_events.json"
    )))
    .expect("the fixture is readable")
}

/// A ledger of the fixture `two_prompts`: its records imported, and its events
/// received as `listen` would receive them. Seven calls, two prompts: four calls
/// are on both paths, two only in the records and one only in the events, and
/// three calls carry no prompt id, one on each of the three ways it can be so.
fn two_prompts_ledger(name: &str) -> PathBuf {
    let ledger = imported(name, "two_prompts");
    let opened = tokenprobe::infra::ledger::open(&ledger).expect("the ledger is opened");
    let received = opened
        .receive_events(two_prompts_events().as_bytes())
        .expect("the events are received");
    assert_eq!(received.ingest().created(), 5);
    ledger
}

/// `output` with `path`, which is where the program wrote the path of the
/// ledger, replaced by the placeholder of the goldens. It is written once.
fn with_placeholder(output: &str, path: &str) -> String {
    assert_eq!(
        output.matches(path).count(),
        1,
        "the path is written once: {output}"
    );
    output.replace(path, LEDGER_PLACEHOLDER)
}

#[test]
fn the_text_of_a_report_of_two_prompts_with_a_price_table_is_the_golden_text() {
    let ledger = two_prompts_ledger("pinned_text");
    let table = prices_fixture("example-2026-12.json");
    let run = in_ledger(&ledger, false, &["report", "--prices", text_of(&table)]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let shown = with_placeholder(&run.stdout, text_of(&ledger));
    assert_eq!(shown, REPORT_TWO_PROMPTS_TEXT);
}

#[test]
fn the_json_of_a_report_of_two_prompts_with_a_price_table_is_the_golden_document() {
    let ledger = two_prompts_ledger("pinned_json");
    let table = prices_fixture("example-2026-12.json");
    let run = in_ledger(&ledger, true, &["report", "--prices", text_of(&table)]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
    // The path as the document writes it: a JSON string, without its quotes.
    let written = serde_json::to_string(text_of(&ledger)).expect("a text is JSON");
    let shown = with_placeholder(&run.stdout, written.trim_matches('"'));
    assert_eq!(shown, REPORT_TWO_PROMPTS_JSON);
}

// ---- report --by prompt ------------------------------------------------------
//
// The ledgers of these tests are made from the fixtures `two_prompts` (see the
// README of the fixtures, which says which call is in which prompt and why a
// call is outside every prompt) and `nested`, with the prompt submissions the
// hook of `UserPromptSubmit` keeps put in by the same intake the program has.

const TWO_PROMPTS_SESSION: &str = "c7000000-0000-4000-8000-000000000000";
const FIRST_PROMPT: &str = "c7000000-0000-4000-8000-0000000000b1";
const SECOND_PROMPT: &str = "c7000000-0000-4000-8000-0000000000b2";
const NESTED_PROMPT: &str = "e1000000-0000-4000-8000-0000000000b1";

/// The input of the hook when the prompt `prompt` of `session` is submitted,
/// with the two members the intake reads and none of the others.
fn prompt_input(session: &str, prompt: &str) -> String {
    json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": session,
        "prompt_id": prompt
    })
    .to_string()
}

/// Gives `input` to the intake of the hook of the ledger, as `tokenprobe hook`
/// does.
fn take_hook(ledger: &Path, input: &str) -> HookOutcome {
    tokenprobe::infra::ledger::open(ledger)
        .expect("the ledger is opened")
        .hook(&mut input.as_bytes())
        .expect("the input is taken")
}

/// Keeps the submission of the prompt `prompt` of `session`.
fn submitted(ledger: &Path, session: &str, prompt: &str) {
    let outcome = take_hook(ledger, &prompt_input(session, prompt));
    assert!(
        matches!(outcome, HookOutcome::Submitted { .. }),
        "{outcome:?}"
    );
}

/// Keeps the submissions of the two prompts of the fixture `two_prompts`.
fn both_submitted(ledger: &Path) {
    submitted(ledger, TWO_PROMPTS_SESSION, FIRST_PROMPT);
    submitted(ledger, TWO_PROMPTS_SESSION, SECOND_PROMPT);
}

/// `report --by prompt --json` with the further arguments.
fn by_prompt(ledger: &Path, further: &[&str]) -> Value {
    let mut arguments = vec!["report", "--by", "prompt"];
    arguments.extend_from_slice(further);
    document(&in_ledger(ledger, true, &arguments))
}

/// The text of `report --by prompt` with the further arguments.
fn by_prompt_text(ledger: &Path, further: &[&str]) -> String {
    let mut arguments = vec!["report", "--by", "prompt"];
    arguments.extend_from_slice(further);
    let run = in_ledger(ledger, false, &arguments);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
    run.stdout
}

/// The groups of a document of `report --by prompt`.
fn groups_of(report: &Value) -> &[Value] {
    report["prompts"]["groups"].as_array().expect("a list")
}

/// The group of the prompt `prompt` of a document of `report --by prompt`.
fn group_of<'a>(report: &'a Value, prompt: &str) -> &'a Value {
    groups_of(report)
        .iter()
        .find(|group| group["prompt"] == prompt)
        .unwrap_or_else(|| panic!("no group of the prompt {prompt} in {report}"))
}

/// What the marker of the ledger says, without the line break.
fn marker_of(ledger: &Path) -> String {
    fs::read_to_string(ledger.join("ledger.json"))
        .expect("the marker is read")
        .trim()
        .to_owned()
}

/// A decimal text as a whole number of the millionth of the millionth, so that
/// amounts are added without a float.
fn scaled(amount: &str) -> u128 {
    let (whole, fraction) = amount.split_once('.').unwrap_or((amount, ""));
    assert!(fraction.len() <= 12, "{amount}");
    let padded = format!("{fraction:0<12}");
    whole.parse::<u128>().expect("a whole part") * 1_000_000_000_000
        + padded.parse::<u128>().expect("a fraction")
}

/// A count that is `null` (a value of a figure that counted nothing) as 0.
fn count_of(value: &Value) -> u128 {
    if value.is_null() {
        0
    } else {
        u128::from(value.as_u64().expect("a count"))
    }
}

/// The amount of a figure of money, 0 when it counted nothing.
fn amount_of(figure: &Value) -> u128 {
    match figure["value"]["amount"].as_str() {
        Some(amount) => scaled(amount),
        None => {
            assert!(figure["value"].is_null(), "{figure}");
            0
        }
    }
}

/// Every number of the figures of a scope, as numbers that can be added, in a
/// fixed order: the five sums of the tokens, what each figure counted and left
/// out, the split, the amounts and the calls left unpriced by each reason.
fn figures_of(scope: &Value) -> Vec<u128> {
    let tokens = &scope["tokens"];
    let split = &scope["cache_write_split"];
    let reported = &scope["reported_cost"];
    let computed = &scope["computed_cost"];
    let mut all = Vec::new();
    for kind in KINDS {
        all.push(count_of(&tokens["value"][kind]));
    }
    for figure in [tokens, split, reported, computed] {
        all.push(count_of(&figure["counted"]));
        all.push(count_of(&figure["absent"]));
    }
    all.push(count_of(&split["value"]["five_minutes"]));
    all.push(count_of(&split["value"]["one_hour"]));
    all.push(amount_of(reported));
    all.push(amount_of(computed));
    for name in UNPRICED {
        all.push(count_of(&computed["unpriced"][name]));
    }
    all
}

/// The first lines of a text, up to the first that starts with `stop`.
fn heading_of<'a>(text: &'a str, stop: &str) -> Vec<&'a str> {
    text.lines()
        .take_while(|line| !line.starts_with(stop))
        .collect()
}

#[test]
fn calls_without_a_prompt_id_are_outside_every_prompt_with_their_reasons() {
    let ledger = two_prompts_ledger("by_prompt_outside");
    let report = by_prompt(&ledger, &[]);
    assert_eq!(report["calls"], 7);
    assert_eq!(report["without_prompt"], 3);
    let outside = &report["prompts"]["outside"];
    assert_eq!(outside["calls"], 3);
    // One reason each: the event alone, the record alone, and both paths with
    // the record's prompt id not read because the event carried none.
    assert_eq!(
        outside["reasons"],
        json!({
            "event_carried_none": 1,
            "transcript_carried_none": 1,
            "event_carried_none_transcript_not_read": 1
        })
    );
    // The other four calls are in the two prompts, two each.
    let groups = groups_of(&report);
    assert_eq!(groups.len(), 2);
    for (group, prompt) in groups.iter().zip([FIRST_PROMPT, SECOND_PROMPT]) {
        assert_eq!(group["session"], TWO_PROMPTS_SESSION);
        assert_eq!(group["prompt"], prompt);
        assert_eq!(group["calls"], 2);
    }

    let text = by_prompt_text(&ledger, &[]);
    has_line(
        &text,
        "outside any prompt: event_carried_none 1, transcript_carried_none 1, \
         event_carried_none_transcript_not_read 1",
    );

    // A ledger of records alone: every reason is there, and the ones that do not
    // apply are 0, not left out.
    let records = imported("by_prompt_outside_records", "prompts");
    let report = by_prompt(&records, &[]);
    assert_eq!(report["calls"], 6);
    assert_eq!(report["without_prompt"], 2);
    let outside = &report["prompts"]["outside"];
    assert_eq!(outside["calls"], 2);
    assert_eq!(
        outside["reasons"],
        json!({
            "event_carried_none": 0,
            "transcript_carried_none": 2,
            "event_carried_none_transcript_not_read": 0
        })
    );
    let in_prompts: u64 = groups_of(&report)
        .iter()
        .map(|group| group["calls"].as_u64().expect("a count"))
        .sum();
    assert_eq!(in_prompts, 4);
}

#[test]
fn the_outside_block_has_one_set_of_figures_and_its_reasons_add_up() {
    let ledger = two_prompts_ledger("by_prompt_outside_figures");
    let table = prices_fixture("example-2026-12.json");
    let report = by_prompt(&ledger, &["--prices", text_of(&table)]);
    let outside = &report["prompts"]["outside"];

    // One set of figures for all the calls outside, and the reasons are counts
    // and not scopes of their own.
    let mut members: Vec<&str> = outside
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    assert_eq!(
        members,
        [
            "cache_write_split",
            "calls",
            "computed_cost",
            "findings",
            "reasons",
            "reported_cost",
            "tokens"
        ]
    );
    let reasons = outside["reasons"].as_object().expect("an object");
    assert_eq!(reasons.len(), 3);
    let added: u64 = reasons
        .values()
        .map(|number| number.as_u64().expect("a count"))
        .sum();
    assert_eq!(added, 3);
    assert_eq!(outside["calls"], 3);

    // The three calls: 5 (event only), 6 (record only) and 7 (both paths).
    assert_eq!(
        outside["tokens"],
        json!({
            "value": {
                "input": 10055,
                "output": 20066,
                "cache_read": 30077,
                "cache_write": 40088,
                "total": 100286
            },
            "counted": 3,
            "absent": 0
        })
    );
    assert_eq!(
        outside["cache_write_split"]["value"],
        json!({"five_minutes": 15033, "one_hour": 25055})
    );
    assert_eq!(outside["reported_cost"]["value"]["amount"], "0.012");
    assert_eq!(outside["reported_cost"]["counted"], 2);
    assert_eq!(outside["reported_cost"]["absent"], 1);
    // The model of call 6 is not in the table: counted as not priced, never as 0.
    assert_eq!(outside["computed_cost"]["value"]["amount"], "0.47109");
    assert_eq!(outside["computed_cost"]["counted"], 2);
    assert_eq!(outside["computed_cost"]["absent"], 1);
    assert_eq!(unpriced_of(&outside["computed_cost"]), [0, 0, 1, 0, 0, 0]);

    let text = by_prompt_text(&ledger, &["--prices", text_of(&table)]);
    has_line(
        &text,
        "outside any prompt: event_carried_none 1, transcript_carried_none 1, \
         event_carried_none_transcript_not_read 1",
    );
    has_line(&text, "  calls: 3");
    has_line(
        &text,
        "  computed cost: 0.47109 usd (2 calls counted, 1 not counted: model not in table 1)",
    );
}

#[test]
fn a_sub_agents_calls_are_in_the_prompt_that_started_it() {
    let ledger = imported("by_prompt_nested", "nested");
    let events = fs::read_to_string(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code_events/nested_events.json"
    )))
    .expect("the fixture is readable");
    let received = tokenprobe::infra::ledger::open(&ledger)
        .expect("the ledger is opened")
        .receive_events(events.as_bytes())
        .expect("the events are received");
    assert_eq!(received.ingest().created(), 4);
    submitted(&ledger, NESTED_SESSION, NESTED_PROMPT);

    let report = by_prompt(&ledger, &[]);
    assert_eq!(report["calls"], 4);
    // The main run and the two sub-agents are runs of the report, and the one
    // prompt holds the calls of all three.
    assert_eq!(report["runs"].as_array().expect("runs is a list").len(), 3);
    let groups = groups_of(&report);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["session"], NESTED_SESSION);
    assert_eq!(groups[0]["prompt"], NESTED_PROMPT);
    assert_eq!(groups[0]["submission"], "seen");
    assert_eq!(groups[0]["calls"], 4);
    assert_eq!(report["prompts"]["outside"]["calls"], 0);
    assert_eq!(groups[0]["tokens"], report["totals"]["tokens"]);
    assert_eq!(
        report["prompts"]["seen_without_calls"],
        json!({"state": "observed", "damaged_files": 0, "prompts": []})
    );
    // The sub-agent's run is named in `runs`, and `runs` is as it is without the
    // option.
    let runs = report["runs"].clone();
    assert_eq!(runs, self::report(&ledger, &[])["runs"]);
    assert!(
        runs.as_array()
            .expect("a list")
            .iter()
            .any(|run| run["run"]["id"] == CHILD)
    );
}

#[test]
fn a_prompt_submitted_with_no_call_is_named_and_has_no_figures() {
    let ledger = two_prompts_ledger("by_prompt_no_call");
    both_submitted(&ledger);
    let third = "c7000000-0000-4000-8000-0000000000b3";
    submitted(&ledger, TWO_PROMPTS_SESSION, third);

    let report = by_prompt(&ledger, &[]);
    assert_eq!(report["prompts"]["submissions"]["in_range"], 3);
    // It is no group of nothing, and it takes no call: the two prompts and the
    // calls outside hold the same seven.
    assert_eq!(groups_of(&report).len(), 2);
    assert!(
        groups_of(&report)
            .iter()
            .all(|group| group["prompt"] != third)
    );
    assert_eq!(report["prompts"]["outside"]["calls"], 3);
    // It is named, with its session and nothing else.
    assert_eq!(
        report["prompts"]["seen_without_calls"],
        json!({
            "state": "observed",
            "damaged_files": 0,
            "prompts": [{"session": TWO_PROMPTS_SESSION, "prompt": third}]
        })
    );

    let text = by_prompt_text(&ledger, &[]);
    has_line(
        &text,
        "submitted with no call in the ledger: observed, 1 of the submissions seen \
         (damaged prompt files: 0)",
    );
    has_line(
        &text,
        &format!("  prompt {third} (session {TWO_PROMPTS_SESSION})"),
    );
    // Under its name there is no figure line: its line is the last of the text.
    let last = format!("  prompt {third} (session {TWO_PROMPTS_SESSION})\n");
    assert!(text.ends_with(&last), "{text}");
}

#[test]
fn a_ledger_with_no_submission_shows_prompts_with_their_submission_not_seen_and_says_not_observed()
{
    let ledger = two_prompts_ledger("by_prompt_format_1");
    // The import of the subagent's transcript wrote the start of its run and the
    // instruction its call answers, kinds of format 2 (ADR-109); no submission
    // was written.
    assert_eq!(marker_of(&ledger), r#"{"v":2}"#);
    assert!(!ledger.join("prompts").exists());

    let report = by_prompt(&ledger, &[]);
    assert_eq!(report["prompts"]["submissions"]["in_range"], 0);
    let groups = groups_of(&report);
    assert_eq!(groups.len(), 2);
    for group in groups {
        assert_eq!(group["submission"], "not_seen");
        assert_eq!(group["calls"], 2);
    }
    // No list is not an empty list: it is not observed which prompts had no call.
    assert_eq!(
        report["prompts"]["seen_without_calls"],
        json!({"state": "not_observed", "damaged_files": 0, "prompts": null})
    );

    let text = by_prompt_text(&ledger, &[]);
    has_line(
        &text,
        "prompt submissions: 0 in range; damaged prompt files: 0, of the whole ledger",
    );
    has_line(
        &text,
        "submitted with no call in the ledger: not_observed, no prompt submission in range \
         (damaged prompt files: 0)",
    );
    assert!(
        text.lines()
            .filter(|line| line.starts_with("prompt c7000000-"))
            .all(|line| line.contains("  submission: not_seen  first call: ")),
        "{text}"
    );

    // Reading it changed nothing: the marker is the same, with no prompt files.
    assert_eq!(marker_of(&ledger), r#"{"v":2}"#);
    assert!(!ledger.join("prompts").exists());
}

#[test]
fn report_by_prompt_of_one_session_reads_only_its_submissions() {
    let ledger = two_prompts_ledger("by_prompt_one_session");
    let nested = fixture("nested");
    document(&in_ledger(&ledger, true, &["import", text_of(&nested)]));
    both_submitted(&ledger);
    let other_without_call = "e1000000-0000-4000-8000-0000000000b9";
    submitted(&ledger, NESTED_SESSION, NESTED_PROMPT);
    submitted(&ledger, NESTED_SESSION, other_without_call);

    let whole = by_prompt(&ledger, &[]);
    assert_eq!(whole["prompts"]["submissions"]["in_range"], 4);
    assert_eq!(groups_of(&whole).len(), 3);

    // The range of the session of `two_prompts`: its two submissions, and the
    // prompt of the other session that no call answers is neither counted nor
    // listed.
    let of_two_prompts = by_prompt(&ledger, &["--session", TWO_PROMPTS_SESSION]);
    assert_eq!(of_two_prompts["calls"], 7);
    assert_eq!(of_two_prompts["prompts"]["submissions"]["in_range"], 2);
    assert_eq!(groups_of(&of_two_prompts).len(), 2);
    assert_eq!(
        of_two_prompts["prompts"]["seen_without_calls"],
        json!({"state": "observed", "damaged_files": 0, "prompts": []})
    );

    // The range of the other: its two submissions, one of them with no call.
    let of_nested = by_prompt(&ledger, &["--session", NESTED_SESSION]);
    assert_eq!(of_nested["calls"], 4);
    assert_eq!(of_nested["prompts"]["submissions"]["in_range"], 2);
    assert_eq!(groups_of(&of_nested).len(), 1);
    assert_eq!(group_of(&of_nested, NESTED_PROMPT)["submission"], "seen");
    assert_eq!(of_nested["prompts"]["outside"]["calls"], 0);
    assert_eq!(
        of_nested["prompts"]["seen_without_calls"],
        json!({
            "state": "observed",
            "damaged_files": 0,
            "prompts": [{"session": NESTED_SESSION, "prompt": other_without_call}]
        })
    );

    // A session the ledger holds no call and no submission of: nothing is
    // observed, and it is not an error.
    let of_none = by_prompt(
        &ledger,
        &["--session", "99999999-0000-4000-8000-000000000000"],
    );
    assert_eq!(of_none["calls"], 0);
    assert_eq!(of_none["prompts"]["submissions"]["in_range"], 0);
    assert!(groups_of(&of_none).is_empty());
    assert_eq!(of_none["prompts"]["outside"]["calls"], 0);
    assert_eq!(
        of_none["prompts"]["seen_without_calls"]["state"],
        "not_observed"
    );
}

#[test]
fn the_prompts_and_the_calls_outside_add_up_to_the_report_in_every_figure() {
    let table = prices_fixture("example-2026-12.json");
    for (name, with_submissions) in [
        ("by_prompt_adds_up", false),
        ("by_prompt_adds_up_seen", true),
    ] {
        let ledger = two_prompts_ledger(name);
        if with_submissions {
            both_submitted(&ledger);
        }
        let run = in_ledger(
            &ledger,
            true,
            &["report", "--by", "prompt", "--prices", text_of(&table)],
        );
        let report = document(&run);
        let totals = &report["totals"];
        assert!(totals["computed_cost"].is_object(), "{totals}");

        // Every figure, and what it counted and left out: the groups and the
        // calls outside make the totals.
        let outside = &report["prompts"]["outside"];
        let mut parts = vec![figures_of(outside)];
        let mut calls = count_of(&outside["calls"]);
        let mut findings = vec![outside["findings"].clone()];
        for group in groups_of(&report) {
            parts.push(figures_of(group));
            calls += count_of(&group["calls"]);
            findings.push(group["findings"].clone());
        }
        let wanted = figures_of(totals);
        assert!(wanted.iter().any(|number| *number > 0));
        for (at, number) in wanted.iter().enumerate() {
            let added: u128 = parts.iter().map(|part| part[at]).sum();
            assert_eq!(added, *number, "{name}: figure {at} of {wanted:?}");
        }
        assert_eq!(calls, count_of(&report["calls"]), "{name}");
        for (kind, number) in report["findings"].as_object().expect("an object") {
            let added: u128 = findings.iter().map(|each| count_of(&each[kind])).sum();
            assert_eq!(added, count_of(number), "{name}: finding {kind}");
        }

        // Where the members stand: `prompts` after `runs`, and `conventions`
        // last; the version is still 1.
        assert_eq!(report["v"], 1);
        let stdout = &run.stdout;
        let runs_at = stdout.find("\"runs\":").expect("runs");
        let prompts_at = stdout.find("\"prompts\":").expect("prompts");
        let conventions_at = stdout.find("\"conventions\":").expect("conventions");
        assert!(
            runs_at < prompts_at && prompts_at < conventions_at,
            "{stdout}"
        );
        assert_eq!(stdout.matches("\"conventions\":").count(), 1);
        assert!(
            report["conventions"]["time"]
                .as_str()
                .is_some_and(|text| !text.is_empty())
        );
        // The heading's own figures are as the report without the option gives
        // them.
        let by_run = self::report(&ledger, &["--prices", text_of(&table)]);
        for member in [
            "calls",
            "totals",
            "runs",
            "findings",
            "without_prompt",
            "cost",
        ] {
            assert_eq!(report[member], by_run[member], "{name}: {member}");
        }
        assert!(by_run.get("prompts").is_none());
        assert!(by_run.get("conventions").is_none());
    }
}

#[test]
fn a_copied_response_is_in_one_prompt_only() {
    const ORIGINAL: &str = "f7000000-0000-4000-8000-000000000001";
    const FORK: &str = "f7000000-0000-4000-8000-000000000002";
    const REQUEST: &str = "req_f7010000000000000000001";
    const MESSAGE: &str = "msg_f7010000000000000000001";

    // The response is in the record of two sessions, as a fork copies it, and the
    // event names the session it was made in.
    let records = fresh_dir("by_prompt_copied_records");
    for session in [ORIGINAL, FORK] {
        let user = json!({
            "type": "user",
            "uuid": format!("{session}-u"),
            "parentUuid": null,
            "promptId": format!("{session}-prompt"),
            "sessionId": session,
            "timestamp": "2026-12-02T09:00:00.000Z",
            "message": {"role": "user", "content": "placeholder"}
        });
        let response = json!({
            "type": "assistant",
            "uuid": format!("{session}-a"),
            "parentUuid": format!("{session}-u"),
            "timestamp": "2026-12-02T09:00:01.000Z",
            "sessionId": session,
            "requestId": REQUEST,
            "message": {
                "id": MESSAGE,
                "model": "model-a",
                "role": "assistant",
                "content": [{"type": "text", "text": "placeholder"}],
                "stop_reason": "end_turn",
                "usage": {
                    "input_tokens": 10,
                    "output_tokens": 20,
                    "cache_read_input_tokens": 30,
                    "cache_creation_input_tokens": 40
                }
            }
        });
        fs::write(
            records.join(format!("{session}.jsonl")),
            format!("{user}\n{response}\n"),
        )
        .expect("the record is written");
    }
    let text = |key: &str, value: &str| json!({"key": key, "value": {"stringValue": value}});
    let int = |key: &str, value: u64| json!({"key": key, "value": {"intValue": value}});
    let body = json!({"resourceLogs": [{
        "resource": {"attributes": [text("service.name", "claude-code")]},
        "scopeLogs": [{
            "scope": {"name": "com.anthropic.claude_code.events", "version": "0.0.0-fixture"},
            "logRecords": [{
                "timeUnixNano": "1796184001000000000",
                "attributes": [
                    text("event.name", "api_request"),
                    text("session.id", ORIGINAL),
                    text("prompt.id", &format!("{ORIGINAL}-prompt")),
                    text("request_id", REQUEST),
                    text("model", "model-a"),
                    int("input_tokens", 10),
                    int("output_tokens", 20),
                    int("cache_read_tokens", 30),
                    int("cache_creation_tokens", 40)
                ]
            }]
        }]
    }]})
    .to_string();
    let ledger = fresh_dir("by_prompt_copied");
    document(&in_ledger(&ledger, true, &["import", text_of(&records)]));
    let received = tokenprobe::infra::ledger::open(&ledger)
        .expect("the ledger is opened")
        .receive_events(body.as_bytes())
        .expect("the events are received");
    assert_eq!(received.ingest().created(), 1);
    submitted(&ledger, ORIGINAL, &format!("{ORIGINAL}-prompt"));
    submitted(&ledger, FORK, &format!("{FORK}-prompt"));

    // One call, so one prompt: the original's. The fork's prompt, which no call of
    // the range answers, is named as submitted with no call.
    let whole = by_prompt(&ledger, &[]);
    assert_eq!(whole["calls"], 1);
    assert_eq!(whole["findings"]["copied"], 1);
    let groups = groups_of(&whole);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["session"], ORIGINAL);
    assert_eq!(groups[0]["prompt"], format!("{ORIGINAL}-prompt"));
    assert_eq!(groups[0]["calls"], 1);
    assert_eq!(whole["prompts"]["outside"]["calls"], 0);
    assert_eq!(
        whole["prompts"]["seen_without_calls"]["prompts"],
        json!([{"session": FORK, "prompt": format!("{FORK}-prompt")}])
    );

    // In the range of each session, the call is in the one prompt of the session
    // that has it, and in the other range there is none.
    let of_original = by_prompt(&ledger, &["--session", ORIGINAL]);
    assert_eq!(of_original["calls"], 1);
    assert_eq!(groups_of(&of_original).len(), 1);
    let of_fork = by_prompt(&ledger, &["--session", FORK]);
    assert_eq!(of_fork["calls"], 0);
    assert!(groups_of(&of_fork).is_empty());
    assert_eq!(of_fork["prompts"]["outside"]["calls"], 0);
}

#[test]
fn a_prompt_submission_without_a_prompt_id_adds_one_unreadable_record_and_its_prompt_is_not_seen() {
    let ledger = two_prompts_ledger("by_prompt_unreadable");
    let before = by_prompt(&ledger, &[]);
    assert_eq!(before["unreadable_records"], 0);
    let marker = marker_of(&ledger);

    let input = json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": TWO_PROMPTS_SESSION
    })
    .to_string();
    let outcome = take_hook(&ledger, &input);
    assert!(matches!(outcome, HookOutcome::Unreadable), "{outcome:?}");

    // One record more of unreadable input, in both groupings, and nothing else
    // changed: no submission was kept, no prompt was seen, and the marker of the
    // ledger is what it was.
    let after = by_prompt(&ledger, &[]);
    assert_eq!(after["unreadable_records"], 1);
    assert_eq!(report(&ledger, &[])["unreadable_records"], 1);
    assert_eq!(after["prompts"], before["prompts"]);
    assert_eq!(after["totals"], before["totals"]);
    assert_eq!(after["prompts"]["submissions"]["in_range"], 0);
    assert!(
        groups_of(&after)
            .iter()
            .all(|group| group["submission"] == "not_seen")
    );
    assert_eq!(
        after["prompts"]["seen_without_calls"]["state"],
        "not_observed"
    );
    assert_eq!(marker_of(&ledger), marker);
    assert!(!ledger.join("prompts").exists());

    // A submission that does name its prompt is seen; the record of unreadable
    // input stays one.
    submitted(&ledger, TWO_PROMPTS_SESSION, FIRST_PROMPT);
    let later = by_prompt(&ledger, &[]);
    assert_eq!(later["unreadable_records"], 1);
    assert_eq!(group_of(&later, FIRST_PROMPT)["submission"], "seen");
    assert_eq!(group_of(&later, SECOND_PROMPT)["submission"], "not_seen");
    assert_eq!(marker_of(&ledger), r#"{"v":2}"#);
}

#[test]
fn damaged_prompt_files_are_under_prompts_and_the_heading_is_unchanged() {
    let ledger = two_prompts_ledger("by_prompt_damaged");
    both_submitted(&ledger);
    let without_option = in_ledger(&ledger, false, &["report"]);
    assert_eq!(without_option.code, Some(0), "{}", without_option.stderr);

    let mut pending = vec![ledger.join("prompts")];
    let mut damaged = None;
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if damaged.is_none() {
                fs::write(&path, "{").expect("damaged");
                damaged = Some(path);
            }
        }
    }
    assert!(damaged.is_some());

    let report = by_prompt(&ledger, &[]);
    // The count of the heading is the count of the other files, and is 0.
    assert_eq!(report["damaged_files"]["count"], 0);
    assert_eq!(report["damaged_files"]["files"], json!([]));
    let under_prompts = &report["prompts"]["damaged_files"];
    assert_eq!(under_prompts["count"], 1);
    let files = under_prompts["files"].as_array().expect("a list");
    assert_eq!(files.len(), 1);
    let path = files[0]["path"].as_str().expect("a path");
    assert!(path.starts_with("prompts/"), "{path}");
    assert!(
        files[0]["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty())
    );
    // The submission the file held is not counted: one prompt is seen and the
    // other is not, and none is named as submitted with no call.
    assert_eq!(report["prompts"]["submissions"]["in_range"], 1);
    let submissions: Vec<&str> = groups_of(&report)
        .iter()
        .map(|group| group["submission"].as_str().expect("a name"))
        .collect();
    assert_eq!(
        submissions.iter().filter(|name| **name == "seen").count(),
        1
    );
    assert_eq!(
        submissions
            .iter()
            .filter(|name| **name == "not_seen")
            .count(),
        1
    );
    assert_eq!(
        report["prompts"]["seen_without_calls"],
        json!({"state": "observed", "damaged_files": 1, "prompts": []})
    );

    // The text says the same, and its heading is the heading of the report
    // without the option, line for line.
    let text = by_prompt_text(&ledger, &[]);
    has_line(&text, "damaged files: 0");
    has_line(
        &text,
        "prompt submissions: 1 in range; damaged prompt files: 1, of the whole ledger",
    );
    assert!(
        text.lines()
            .any(|line| line.starts_with("  prompts/") && line.contains(": ")),
        "{text}"
    );
    has_line(
        &text,
        "submitted with no call in the ledger: observed, 0 of the submissions seen \
         (damaged prompt files: 1)",
    );
    assert_eq!(
        heading_of(&text, "prompt submissions:"),
        heading_of(&without_option.stdout, "run: ")
    );

    // The report without the option does not read the prompt files: its bytes are
    // what they were.
    let again = in_ledger(&ledger, false, &["report"]);
    assert_eq!(again.stdout, without_option.stdout);
}
