//! `tokenprobe classes` and `tokenprobe label`, run as a program over a ledger
//! made by importing the core's synthetic fixtures with the command itself
//! (#69, #70, #71).
#![cfg(feature = "cli")]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod provided;

const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code"
    ))
    .join(name)
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("classes")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    fs::canonicalize(&dir).expect("the directory has a path")
}

fn text_of(path: &Path) -> &str {
    path.to_str().expect("a text path")
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn in_ledger(ledger: &Path, json: bool, arguments: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .arg("--ledger")
        .arg(ledger)
        .args(if json { &["--json"][..] } else { &[][..] })
        .args(arguments)
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA")
        .output()
        .expect("the program runs");
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("standard output is text"),
        stderr: String::from_utf8(output.stderr).expect("standard error is text"),
    }
}

fn document(run: &Run) -> Value {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
}

fn failure(run: &Run) -> String {
    assert_eq!(
        run.code,
        Some(2),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stdout, "");
    run.stderr.trim_end_matches('\n').to_owned()
}

fn imported(name: &str) -> (PathBuf, PathBuf) {
    let dir = fresh_dir(name);
    let ledger = dir.join("ledger");
    document(&in_ledger(
        &ledger,
        true,
        &["import", text_of(&fixture("two_sessions"))],
    ));
    (dir, ledger)
}

/// `classes` with `source` (`--rules <FILE>` or `--template <NAME>`) and
/// `--sorted`, which succeeds: its header, the lines of the calls and its end.
fn sorted(ledger: &Path, source: [&str; 2]) -> (Value, Vec<Value>, Value) {
    let run = in_ledger(
        ledger,
        false,
        &["classes", source[0], source[1], "--sorted"],
    );
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let mut lines: Vec<Value> = run
        .stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
        .collect();
    let end = lines.pop().expect("an end line");
    let header = lines.remove(0);
    assert!(!lines.is_empty(), "{}", run.stdout);
    (header, lines, end)
}

const CONVENTIONAL: [&str; 2] = ["--template", "conventional"];

#[test]
fn the_header_names_what_the_kinds_were_read_with_as_reconcile_does() {
    let (_, ledger) = imported("sources");
    let (header, _, _) = sorted(&ledger, CONVENTIONAL);
    let sources = header["kind_sources"].as_array().expect("a list");
    assert!(!sources.is_empty());
    let reconcile = in_ledger(&ledger, true, &["reconcile"]);
    let reconciled: Value =
        serde_json::from_str(&reconcile.stdout).expect("standard output is one JSON document");
    assert_eq!(header["kind_sources"], reconciled["kind_sources"]);
}

#[test]
fn what_the_user_wrote_is_refused_before_the_ledger_is_looked_for() {
    let dir = fresh_dir("before_ledger");
    let absent = dir.join("absent");
    let rules = dir.join("bad.json");
    fs::write(&rules, provided::rules("b", &[("{}", "fix")])).expect("written");
    let cases: [(&[&str], &str); 3] = [
        (
            &["classes", "--rules", text_of(&rules), "--sorted"],
            "names no member",
        ),
        (
            &["label", "--session", SESSION_A, ""],
            "the label given is not valid",
        ),
        (
            &["label", "--session", "", "fix"],
            "the session id given to --session is not valid",
        ),
    ];
    for (arguments, about) in cases {
        let line = failure(&in_ledger(&absent, false, arguments));
        // The error is about what was written, not that this is not a ledger,
        // and no ledger is made.
        assert!(line.contains(about), "{arguments:?}: {line}");
        assert!(!line.contains("not a ledger"), "{arguments:?}: {line}");
        assert!(!absent.exists(), "{arguments:?}");
    }
}

#[test]
fn a_label_puts_the_calls_of_its_session_in_its_kind_and_the_last_label_counts() {
    let (_, ledger) = imported("labelled");
    let first = document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_A, "feat"],
    ));
    assert_eq!(first["kept"], "new");
    assert_eq!(first["label"]["follows"], Value::Null);
    let second = document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_A, "fix"],
    ));
    assert_eq!(second["label"]["follows"], first["label"]["key"]);

    let (_, entries, _) = sorted(&ledger, CONVENTIONAL);
    assert!(entries.iter().any(|entry| entry["session"] == SESSION_A));
    for entry in &entries {
        let expected = if entry["session"] == SESSION_A {
            serde_json::json!(["account", "fix"])
        } else {
            // No row reads the call but those of the purpose, which no event said.
            serde_json::json!(["not_observed", null])
        };
        let class = &entry["class"];
        assert_eq!(
            serde_json::json!([class["place"], class["name"]]),
            expected,
            "{entry}"
        );
    }
}

#[test]
fn a_rule_that_names_the_agent_s_type_covers_the_agents_and_not_the_main_runs() {
    let (dir, ledger) = imported("by_agent");
    let rules = dir.join("rules.json");
    fs::write(
        &rules,
        provided::rules(
            "by-agent",
            &[(r#"{"agent": "general-purpose"}"#, "research")],
        ),
    )
    .expect("written");
    let (_, entries, _) = sorted(&ledger, ["--rules", text_of(&rules)]);
    let mut places = BTreeSet::new();
    for entry in &entries {
        let (place, account) = if entry["run"]["kind"] == "main" {
            ("unclassified", Value::Null)
        } else {
            ("account", Value::from(provided::account("research")))
        };
        assert_eq!(entry["class"]["place"], place, "{entry}");
        assert_eq!(entry["class"]["account"], account, "{entry}");
        places.insert(place);
    }
    assert_eq!(places.len(), 2);
}

#[test]
fn the_text_of_a_label_names_the_session_and_the_label() {
    let (_, ledger) = imported("text");
    let label = in_ledger(&ledger, false, &["label", "--session", SESSION_B, "test"]);
    assert_eq!(label.code, Some(0));
    assert!(label.stdout.contains(&format!(
        "label kept: the session {SESSION_B} is labelled test"
    )));
}

#[test]
fn a_template_is_printed_without_a_ledger_for_the_provided_chart_and_says_so() {
    let dir = fresh_dir("print");
    let ledger = dir.join("none");
    let run = in_ledger(
        &ledger,
        false,
        &["classes", "--template", "conventional", "--print"],
    );
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let rules: Value = serde_json::from_str(&run.stdout).expect("JSON");
    assert_eq!(rules["chart"], provided::chart());
    assert!(run.stderr.contains("is not a ledger"), "{}", run.stderr);
    assert!(!ledger.exists());
}

#[test]
fn what_is_refused_writes_nothing_and_says_why() {
    let (dir, ledger) = imported("refused");
    let message = failure(&in_ledger(
        &ledger,
        true,
        &["label", "--session", "no-such-session", "fix"],
    ));
    assert!(message.contains("the label is not recorded"), "{message}");
    assert!(message.contains("no call of the session"), "{message}");
    let message = failure(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_A, ""],
    ));
    assert!(
        message.contains("the label given is not valid"),
        "{message}"
    );
    let rules = dir.join("bad.json");
    fs::write(&rules, provided::rules("b", &[("{}", "fix")])).expect("written");
    let message = failure(&in_ledger(
        &ledger,
        true,
        &["classes", "--rules", text_of(&rules), "--sorted"],
    ));
    assert!(message.contains("names no member"), "{message}");
    assert!(!ledger.join("labels").exists());
}

#[test]
fn rules_that_list_kinds_are_refused_with_what_to_change() {
    let (dir, ledger) = imported("old_rules");
    let rules = dir.join("old.json");
    fs::write(
        &rules,
        r#"{"v": 1, "id": "b", "version": "1", "date": "2026-12-13", "kinds": ["a"], "kind_rules": [], "share_rules": []}"#,
    )
    .expect("written");
    let line = failure(&in_ledger(
        &ledger,
        false,
        &["classes", "--rules", text_of(&rules), "--sorted"],
    ));
    for said in [
        "`v` is 1",
        "`chart`",
        "`account`",
        "tokenprobe classes --template conventional --print",
        "tokenprobe account list",
    ] {
        assert!(line.contains(said), "{said}: {line}");
    }
}

#[test]
fn rules_of_a_chart_the_ledger_does_not_have_are_refused() {
    let (dir, ledger) = imported("other_chart");
    let rules = dir.join("rules.json");
    let other = "01a00000-0000-7000-8000-000000000001";
    fs::write(
        &rules,
        provided::rules("b", &[(r#"{"run": "main"}"#, "fix")]).replace(&provided::chart(), other),
    )
    .expect("written");
    let line = failure(&in_ledger(
        &ledger,
        false,
        &["classes", "--rules", text_of(&rules), "--sorted"],
    ));
    assert!(
        line.contains(&format!("the ledger has no chart {other}"))
            && line.contains("tokenprobe chart import"),
        "{line}"
    );
}

#[test]
fn the_rules_and_the_template_are_one_choice_the_parser_enforces() {
    let (dir, ledger) = imported("choice");
    let rules = dir.join("rules.json");
    for arguments in [
        &["classes", "--sorted"][..],
        &[
            "classes",
            "--template",
            "conventional",
            "--rules",
            text_of(&rules),
            "--sorted",
        ][..],
    ] {
        let run = in_ledger(&ledger, false, arguments);
        assert_eq!(run.code, Some(2), "{arguments:?}: {}", run.stderr);
        assert_eq!(run.stdout, "");
        assert!(run.stderr.contains("--rules"), "{}", run.stderr);
        assert!(run.stderr.contains("--template"), "{}", run.stderr);
    }
}

#[test]
fn label_takes_the_session_as_an_option_like_correct() {
    let (_, ledger) = imported("label_option");
    let kept = document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_A, "feat"],
    ));
    assert_eq!(kept["kept"], "new");
    // The session is not a positional argument any more.
    let run = in_ledger(&ledger, true, &["label", SESSION_A, "fix"]);
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("--session"), "{}", run.stderr);
}

#[test]
fn a_directory_that_is_not_a_ledger_is_refused_and_nothing_is_made_in_it() {
    let dir = fresh_dir("not_a_ledger");
    let absent = dir.join("absent");
    let empty = dir.join("empty");
    fs::create_dir(&empty).expect("a directory");
    let cases: [&[&str]; 2] = [
        &["classes", "--template", "conventional", "--sorted"],
        &["label", "--session", SESSION_A, "feat"],
    ];
    for path in [&absent, &empty] {
        for arguments in cases {
            let line = failure(&in_ledger(path, false, arguments));
            assert!(
                line.contains(&format!("{} is not a ledger", text_of(path))),
                "{arguments:?}: {line}"
            );
        }
    }
    assert!(!absent.exists());
    assert_eq!(fs::read_dir(&empty).expect("a directory").count(), 0);
}

#[test]
fn a_label_file_that_cannot_be_read_is_named_in_the_end_line_and_labels_nothing() {
    let (_, ledger) = imported("damaged");
    document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_A, "fix"],
    ));
    let labels = ledger.join("labels");
    let mut damaged = Vec::new();
    let mut pending = vec![labels];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                fs::write(&path, "{").expect("damaged");
                damaged.push(path);
            }
        }
    }
    assert_eq!(damaged.len(), 1);
    let (_, entries, end) = sorted(&ledger, CONVENTIONAL);
    assert_eq!(end["damaged_files"]["count"], 1);
    let file = &end["damaged_files"]["files"][0];
    let path = file["path"].as_str().expect("a path");
    assert!(path.starts_with("labels/"), "{path}");
    assert!(
        file["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty())
    );
    for entry in &entries {
        assert_eq!(entry["class"]["place"], "not_observed", "{entry}");
    }
}
