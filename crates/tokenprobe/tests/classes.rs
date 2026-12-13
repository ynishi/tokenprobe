//! `tokenprobe classes` and `tokenprobe label`, run as a program over a ledger
//! made by importing the core's synthetic fixtures with the command itself
//! (#69, #70, #71).
#![cfg(feature = "cli")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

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

fn number(value: &Value) -> u64 {
    value.as_u64().expect("a count")
}

/// The calls of the kind named `kind` in a document of `classes`.
fn calls_of_kind(doc: &Value, kind: &str) -> u64 {
    number(
        &doc["kinds"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|item| item["kind"] == kind)
            .unwrap_or_else(|| panic!("{kind} is listed"))["calls"],
    )
}

fn assert_each_axis_adds_up(doc: &Value) {
    let whole = number(&doc["totals"]["calls"]);
    let kinds: u64 = doc["kinds"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| number(&item["calls"]))
        .sum();
    assert_eq!(kinds, whole);
    let shares: u64 = ["direct", "indirect", "unclassified"]
        .iter()
        .map(|name| number(&doc["shares"][name]["calls"]))
        .sum();
    assert_eq!(shares, whole);
}

#[test]
fn without_labels_the_template_leaves_every_call_unclassified_and_direct() {
    let (_, ledger) = imported("unlabelled");
    let doc = document(&in_ledger(
        &ledger,
        true,
        &["classes", "--template", "conventional"],
    ));
    assert_eq!(doc["rules"]["id"], "conventional");
    assert_eq!(doc["rules"]["sha256"].as_str().map(str::len), Some(64));
    let whole = number(&doc["totals"]["calls"]);
    assert!(whole > 0);
    assert_eq!(calls_of_kind(&doc, "unclassified"), whole);
    assert_eq!(number(&doc["shares"]["direct"]["calls"]), whole);
    assert_each_axis_adds_up(&doc);
    let report = document(&in_ledger(&ledger, true, &["report"]));
    assert_eq!(doc["totals"]["tokens"], report["totals"]["tokens"]);
}

#[test]
fn a_label_puts_the_calls_of_its_session_in_its_kind_and_the_last_label_counts() {
    let (_, ledger) = imported("labelled");
    let first = document(&in_ledger(&ledger, true, &["label", SESSION_A, "feat"]));
    assert_eq!(first["kept"], "new");
    assert_eq!(first["label"]["follows"], Value::Null);
    let second = document(&in_ledger(&ledger, true, &["label", SESSION_A, "fix"]));
    assert_eq!(second["label"]["follows"], first["label"]["key"]);

    let doc = document(&in_ledger(
        &ledger,
        true,
        &["classes", "--template", "conventional"],
    ));
    let only_a = document(&in_ledger(
        &ledger,
        true,
        &[
            "classes",
            "--template",
            "conventional",
            "--session",
            SESSION_A,
        ],
    ));
    let calls_a = number(&only_a["totals"]["calls"]);
    assert_eq!(calls_of_kind(&doc, "fix"), calls_a);
    assert_eq!(calls_of_kind(&doc, "feat"), 0);
    assert_each_axis_adds_up(&doc);
    for run in doc["runs"].as_array().expect("a list") {
        let expected = if run["session"] == SESSION_A {
            "fix"
        } else {
            "unclassified"
        };
        assert_eq!(run["kind"], expected, "{run}");
    }
}

#[test]
fn a_rule_that_names_the_agent_s_type_covers_the_agents_and_not_the_main_runs() {
    let (dir, ledger) = imported("by_agent");
    let rules = dir.join("rules.json");
    fs::write(
        &rules,
        r#"{
  "v": 1,
  "id": "by-agent",
  "version": "1",
  "date": "2026-12-13",
  "kinds": ["delegated"],
  "kind_rules": [{ "when": { "agent": "general-purpose" }, "kind": "delegated" }],
  "share_rules": []
}
"#,
    )
    .expect("written");
    let doc = document(&in_ledger(
        &ledger,
        true,
        &["classes", "--rules", text_of(&rules)],
    ));
    assert!(calls_of_kind(&doc, "delegated") > 0);
    assert!(calls_of_kind(&doc, "unclassified") > 0);
    assert_eq!(
        number(&doc["shares"]["unclassified"]["calls"]),
        number(&doc["totals"]["calls"])
    );
    for run in doc["runs"].as_array().expect("a list") {
        let expected = if run["run"]["kind"] == "main" {
            "unclassified"
        } else {
            "delegated"
        };
        assert_eq!(run["kind"], expected, "{run}");
    }
    assert_each_axis_adds_up(&doc);
}

#[test]
fn the_text_names_the_rules_and_each_kind() {
    let (_, ledger) = imported("text");
    document(&in_ledger(&ledger, true, &["label", SESSION_B, "docs"]));
    let run = in_ledger(&ledger, false, &["classes", "--template", "conventional"]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert!(
        run.stdout
            .contains("rules: conventional version 1 (2026-12-13, sha256 ")
    );
    assert!(run.stdout.contains("kind docs:"));
    assert!(run.stdout.contains("kind unclassified:"));
    assert!(run.stdout.contains("share direct:"));
    let label = in_ledger(&ledger, false, &["label", SESSION_B, "test"]);
    assert_eq!(label.code, Some(0));
    assert!(label.stdout.contains(&format!(
        "label kept: the session {SESSION_B} is labelled test"
    )));
}

#[test]
fn a_template_is_printed_without_a_ledger() {
    let dir = fresh_dir("print");
    let ledger = dir.join("none");
    let run = in_ledger(
        &ledger,
        false,
        &["classes", "--template", "conventional", "--print"],
    );
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, tokenprobe::infra::classes::CONVENTIONAL);
    assert!(!ledger.exists());
}

#[test]
fn what_is_refused_writes_nothing_and_says_why() {
    let (dir, ledger) = imported("refused");
    let message = failure(&in_ledger(
        &ledger,
        true,
        &["label", "no-such-session", "fix"],
    ));
    assert!(message.contains("the label is not recorded"), "{message}");
    assert!(message.contains("no call of the session"), "{message}");
    let message = failure(&in_ledger(&ledger, true, &["label", SESSION_A, ""]));
    assert!(
        message.contains("the label given is not valid"),
        "{message}"
    );
    let message = failure(&in_ledger(&ledger, true, &["classes"]));
    assert!(
        message.contains("--rules FILE and --template NAME"),
        "{message}"
    );
    let rules = dir.join("bad.json");
    fs::write(
        &rules,
        r#"{"v": 1, "id": "b", "version": "1", "date": "2026-12-13", "kinds": ["a"], "kind_rules": [{"when": {}, "kind": "a"}], "share_rules": []}"#,
    )
    .expect("written");
    let message = failure(&in_ledger(
        &ledger,
        true,
        &["classes", "--rules", text_of(&rules)],
    ));
    assert!(message.contains("names no member"), "{message}");
    assert!(!ledger.join("labels").exists());
}
