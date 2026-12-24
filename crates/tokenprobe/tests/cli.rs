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

/// The members of a report, in no order: the state of the intake and nothing
/// that is added up.
const REPORT_MEMBERS: [&str; 9] = [
    "calls",
    "damaged_files",
    "findings",
    "ledger",
    "seen_without_calls",
    "session",
    "unreadable_records",
    "v",
    "without_prompt",
];

#[test]
fn a_report_is_the_state_of_the_intake_and_adds_up_no_token_and_no_cost() {
    let ledger = imported("report_nested", "nested");
    let report = report(&ledger, &[]);

    let mut members: Vec<&str> = report
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    assert_eq!(members, REPORT_MEMBERS);
    assert_eq!(report["v"], 2);
    assert_eq!(
        report["ledger"]["path"],
        ledger.to_str().expect("a text path")
    );
    assert_eq!(report["ledger"]["from"], "argument");
    assert_eq!(report["session"], Value::Null);
    assert_eq!(report["calls"], 4);
    assert_eq!(report["without_prompt"], 0);
    assert_eq!(report["unreadable_records"], 0);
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
}

#[test]
fn a_report_of_one_session_has_the_calls_of_that_session_and_of_another_none() {
    let ledger = imported("report_one_of_two", "two_sessions");
    assert_eq!(report(&ledger, &[])["calls"], 5);
    for (session, calls) in [(SESSION_A, 3), (SESSION_B, 2), ("no-such-session", 0)] {
        let of_session = report(&ledger, &["--session", session]);
        assert_eq!(of_session["session"], session);
        assert_eq!(of_session["calls"], calls);
    }
}

const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";
#[test]
fn a_report_of_an_empty_ledger_succeeds_with_no_calls() {
    let ledger = fresh_dir("report_empty");
    // A directory with nothing in it is not a ledger; opening it to write
    // makes one.
    tokenprobe::infra::ledger::open(&ledger).expect("the ledger is made");
    let report = report(&ledger, &[]);
    assert_eq!(report["calls"], 0);
    assert_eq!(report["damaged_files"]["count"], 0);
    assert_eq!(report["without_prompt"], 0);
    assert_eq!(report["unreadable_records"], 0);
}

#[test]
fn a_fact_file_that_cannot_be_read_is_a_damaged_file_and_the_report_goes_on() {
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
    has_line(text, "findings: no findings");
    has_line(text, "calls without a prompt id: 0");
    has_line(text, "unreadable records: 0");
    has_line(text, "damaged files: 0");
    has_line(
        text,
        "submitted with no call in the ledger: not_observed, no prompt submission in range \
         (damaged prompt files: 0)",
    );
    // No token and no cost is added up in it (REQ-62); the path of the ledger
    // is on the first line.
    for line in text.lines().skip(1) {
        assert!(!line.contains("token") && !line.contains("cost"), "{line}");
    }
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

/// The path as text.
fn text_of(path: &Path) -> &str {
    path.to_str().expect("a text path")
}

// ---- report: the bytes it writes, pinned -------------------------------------

/// The text of `report` over the whole of the fixture `two_prompts`, with one
/// prompt submitted that has no call, and its JSON. They were written by hand
/// from the records and the events of the fixture, never made with the program,
/// and a change of one byte of what `report` writes moves them. The path of the
/// ledger, which is not the same in every run, is `<LEDGER>` in them.
const REPORT_TWO_PROMPTS_TEXT: &str = include_str!("golden/report-two-prompts.txt");
const REPORT_TWO_PROMPTS_JSON: &str = include_str!("golden/report-two-prompts-v2.json");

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
fn the_report_of_two_prompts_is_the_golden_text_and_the_golden_document() {
    let ledger = two_prompts_ledger("pinned");
    both_submitted(&ledger);
    submitted(&ledger, TWO_PROMPTS_SESSION, THIRD_PROMPT);

    let run = in_ledger(&ledger, false, &["report"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let shown = with_placeholder(&run.stdout, text_of(&ledger));
    assert_eq!(shown, REPORT_TWO_PROMPTS_TEXT);

    let run = in_ledger(&ledger, true, &["report"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
    // The path as the document writes it: a JSON string, without its quotes.
    let written = serde_json::to_string(text_of(&ledger)).expect("a text is JSON");
    let shown = with_placeholder(&run.stdout, written.trim_matches('"'));
    assert_eq!(shown, REPORT_TWO_PROMPTS_JSON);
}

// ---- report: the prompts submitted with no call -------------------------------
//
// The ledgers of these tests are made from the fixtures `two_prompts` (see the
// README of the fixtures) and `nested`, with the prompt submissions the hook of
// `UserPromptSubmit` keeps put in by the same intake the program has.

const TWO_PROMPTS_SESSION: &str = "c7000000-0000-4000-8000-000000000000";
const FIRST_PROMPT: &str = "c7000000-0000-4000-8000-0000000000b1";
const SECOND_PROMPT: &str = "c7000000-0000-4000-8000-0000000000b2";
/// A prompt no call of the fixture answers.
const THIRD_PROMPT: &str = "c7000000-0000-4000-8000-0000000000b3";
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

/// What the marker of the ledger says, without the line break.
fn marker_of(ledger: &Path) -> String {
    fs::read_to_string(ledger.join("ledger.json"))
        .expect("the marker is read")
        .trim()
        .to_owned()
}

#[test]
fn the_prompt_a_copied_response_was_not_made_in_is_one_with_no_call() {
    const ORIGINAL: &str = "f7000000-0000-4000-8000-000000000001";
    const FORK: &str = "f7000000-0000-4000-8000-000000000002";
    const REQUEST: &str = "req_f7010000000000000000001";
    const MESSAGE: &str = "msg_f7010000000000000000001";

    // The response is in the record of two sessions, as a fork copies it, and the
    // event names the session it was made in.
    let records = fresh_dir("report_copied_records");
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
    let ledger = fresh_dir("report_copied");
    document(&in_ledger(&ledger, true, &["import", text_of(&records)]));
    let received = tokenprobe::infra::ledger::open(&ledger)
        .expect("the ledger is opened")
        .receive_events(body.as_bytes())
        .expect("the events are received");
    assert_eq!(received.ingest().created(), 1);
    submitted(&ledger, ORIGINAL, &format!("{ORIGINAL}-prompt"));
    submitted(&ledger, FORK, &format!("{FORK}-prompt"));

    // One call, made in the original's prompt. The fork's prompt, which no call
    // of the range answers, is named as submitted with no call.
    let whole = report(&ledger, &[]);
    assert_eq!(whole["calls"], 1);
    assert_eq!(whole["findings"]["copied"], 1);
    assert_eq!(
        whole["seen_without_calls"]["prompts"],
        json!([{"session": FORK, "prompt": format!("{FORK}-prompt")}])
    );
}

#[test]
fn a_ledger_with_no_submission_says_not_observed_and_not_an_empty_list() {
    let ledger = two_prompts_ledger("report_no_submission");
    assert!(!ledger.join("prompts").exists());
    assert_eq!(
        report(&ledger, &[])["seen_without_calls"],
        json!({"state": "not_observed", "damaged_files": 0, "prompts": null})
    );
    // Reading it changed nothing.
    assert_eq!(marker_of(&ledger), r#"{"v":2}"#);
    assert!(!ledger.join("prompts").exists());

    both_submitted(&ledger);
    assert_eq!(
        report(&ledger, &[])["seen_without_calls"],
        json!({"state": "observed", "damaged_files": 0, "prompts": []})
    );
}

#[test]
fn a_report_of_one_session_names_only_the_prompts_of_that_session() {
    let ledger = two_prompts_ledger("report_prompts_one_session");
    let nested = fixture("nested");
    document(&in_ledger(&ledger, true, &["import", text_of(&nested)]));
    both_submitted(&ledger);
    let without_call = "e1000000-0000-4000-8000-0000000000b9";
    submitted(&ledger, NESTED_SESSION, NESTED_PROMPT);
    submitted(&ledger, NESTED_SESSION, without_call);

    assert_eq!(
        report(&ledger, &["--session", TWO_PROMPTS_SESSION])["seen_without_calls"],
        json!({"state": "observed", "damaged_files": 0, "prompts": []})
    );
    assert_eq!(
        report(&ledger, &["--session", NESTED_SESSION])["seen_without_calls"],
        json!({
            "state": "observed",
            "damaged_files": 0,
            "prompts": [{"session": NESTED_SESSION, "prompt": without_call}]
        })
    );
    // A session the ledger holds no submission of: nothing is observed, and it
    // is not an error.
    let of_none = report(&ledger, &["--session", "no-such-session"]);
    assert_eq!(of_none["seen_without_calls"]["state"], "not_observed");
}

#[test]
fn a_prompt_submission_without_a_prompt_id_adds_one_unreadable_record_and_no_submission() {
    let ledger = two_prompts_ledger("report_unreadable_submission");
    assert_eq!(report(&ledger, &[])["unreadable_records"], 0);
    let input = json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": TWO_PROMPTS_SESSION
    })
    .to_string();
    let outcome = take_hook(&ledger, &input);
    assert!(matches!(outcome, HookOutcome::Unreadable), "{outcome:?}");

    let after = report(&ledger, &[]);
    assert_eq!(after["unreadable_records"], 1);
    assert_eq!(after["seen_without_calls"]["state"], "not_observed");
    assert!(!ledger.join("prompts").exists());
}

#[test]
fn a_prompt_file_that_cannot_be_read_is_named_among_the_damaged_files() {
    let ledger = two_prompts_ledger("report_damaged_prompt");
    submitted(&ledger, TWO_PROMPTS_SESSION, THIRD_PROMPT);
    let mut pending = vec![ledger.join("prompts")];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                fs::write(&path, "{").expect("damaged");
            }
        }
    }

    let report = report(&ledger, &[]);
    assert_eq!(report["damaged_files"]["count"], 1);
    let path = report["damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("prompts/"), "{path}");
    // The submission the file held is not read, so nothing is observed, and the
    // count of the damaged files says why.
    assert_eq!(
        report["seen_without_calls"],
        json!({"state": "not_observed", "damaged_files": 1, "prompts": null})
    );
}

// ---- what the program no longer does -------------------------------------------

#[test]
fn the_commands_and_options_that_added_up_or_judged_are_usage_errors() {
    for argv in [
        vec!["outcomes", "--template", "tag"],
        vec!["measure", "--template", "tag"],
        vec!["report", "--prices", "t.json"],
        vec!["report", "--by", "work"],
        vec!["links", "--estimates"],
        vec!["links", "--prices", "t.json"],
        vec!["classes", "--template", "conventional"],
        vec!["export", "--format", "json", "--prices", "t.json"],
        vec!["work", "say", "w", "done"],
        vec!["work", "export", "--template", "tag"],
    ] {
        let run = tokenprobe(&argv, &[]);
        assert_eq!(run.code, Some(2), "{argv:?}");
        assert_eq!(run.stdout, "", "{argv:?}");
        assert!(run.stderr.contains("Usage"), "{argv:?}: {}", run.stderr);
    }
}
