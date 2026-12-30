//! The command `hook` as Claude Code runs it: an event on standard input, an answer on standard
//! output.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

/// The place of a ledger that is not there yet, in a directory that is.
fn ledger(test: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("hook_{test}"));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory.join("ledger.jsonl")
}

fn ran(ledger: &Path, args: &[&str], input: &[u8], attended: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command.env_remove("CLAUDE_CODE_SESSION_ATTENDED");
    if let Some(attended) = attended {
        command.env("CLAUDE_CODE_SESSION_ATTENDED", attended);
    }
    let mut child = command
        .arg("--ledger")
        .arg(ledger)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    out
}

/// The answer to an event, none when nothing is written.
fn hook(ledger: &Path, event: Value, attended: Option<&str>) -> Option<Value> {
    let out = ran(ledger, &["hook"], event.to_string().as_bytes(), attended);
    let text = String::from_utf8(out.stdout).unwrap();
    (!text.is_empty()).then(|| serde_json::from_str(&text).unwrap())
}

fn event(name: &str, prompt: &str) -> Value {
    json!({
        "hook_event_name": name,
        "session_id": "session-a",
        "prompt_id": prompt,
        "stop_hook_active": false,
        "prompt": "the words of the message",
        "cwd": "/srv/work/place",
        "transcript_path": "/srv/work/record.jsonl",
    })
}

/// A call of `label` that was done.
fn labelled(prompt: &str, input: Value) -> Value {
    let mut event = event("PostToolUse", prompt);
    event["tool_name"] = "mcp__tokenprobe__label".into();
    event["tool_input"] = input;
    event
}

fn told(answer: Option<Value>) -> String {
    let answer = answer.expect("an answer");
    let text = &answer["hookSpecificOutput"]["additionalContext"];
    text.as_str().unwrap().to_string()
}

fn is_held(ledger: &Path, prompt: &str) -> bool {
    let answer = hook(ledger, event("Stop", prompt), Some("1"));
    answer.is_some_and(|answer| answer["decision"] == "block")
}

#[test]
fn each_event_has_its_answer_and_no_prompt_or_path_is_in_it() {
    let ledger = ledger("events");
    let prompt = hook(&ledger, event("UserPromptSubmit", "p1"), None).unwrap();
    assert_eq!(
        prompt["hookSpecificOutput"]["hookEventName"],
        "UserPromptSubmit"
    );
    let subagent = hook(&ledger, event("SubagentStart", "p1"), None);
    assert!(told(subagent).contains("for this subagent"));
    let stop = hook(&ledger, event("Stop", "p1"), Some("1")).unwrap();
    assert_eq!(stop["decision"], "block");
    let label = labelled("p1", json!({ "account": "fix" }));
    assert_eq!(hook(&ledger, label, None), None);

    let all = [prompt.to_string(), stop.to_string()].concat();
    for kept in ["the words of the message", "/srv/work"] {
        assert!(!all.contains(kept), "{all}");
    }
}

#[test]
fn what_cannot_be_taken_is_answered_with_nothing() {
    let ledger = ledger("broken");
    for input in [
        "not json",
        "{}",
        r#"{"hook_event_name":"SessionStart","session_id":"a"}"#,
    ] {
        let out = ran(&ledger, &["hook"], input.as_bytes(), Some("1"));
        assert!(out.stdout.is_empty(), "{input}");
    }

    // A ledger that cannot be read.
    std::fs::create_dir(&ledger).unwrap();
    for name in ["UserPromptSubmit", "Stop"] {
        let input = event(name, "p1").to_string();
        let out = ran(&ledger, &["hook"], input.as_bytes(), Some("1"));
        assert!(out.stdout.is_empty() && !out.stderr.is_empty(), "{name}");
    }
    std::fs::remove_dir(&ledger).unwrap();

    // A mark that cannot be read.
    let mark = ledger.with_file_name("ledger.jsonl.hook").join("session-a");
    std::fs::create_dir_all(&mark).unwrap();
    let input = event("Stop", "p1").to_string();
    let out = ran(&ledger, &["hook"], input.as_bytes(), Some("1"));
    assert!(out.stdout.is_empty() && !out.stderr.is_empty());
}

#[test]
fn a_label_of_the_prompt_lets_the_agent_stop() {
    let ledger = ledger("marked");
    let label = labelled("p1", json!({ "account": "fix", "tags": ["#a"] }));
    hook(&ledger, label, None);
    assert!(!is_held(&ledger, "p1"));
    assert!(is_held(&ledger, "p2"));
}

#[test]
fn a_label_of_a_subagent_or_of_tags_alone_is_none_of_the_prompt() {
    let ledger = ledger("unmarked");
    let mut within = labelled("p1", json!({ "account": "fix" }));
    within["agent_id"] = "a1".into();
    hook(&ledger, within, None);
    let of_one = labelled("p1", json!({ "account": "fix", "agent": "a1" }));
    hook(&ledger, of_one, None);
    hook(&ledger, labelled("p1", json!({ "tags": ["#a"] })), None);
    assert!(is_held(&ledger, "p1"));
}

#[test]
fn the_agent_is_not_held_twice_nor_when_no_person_is_there() {
    let ledger = ledger("unheld");
    let mut again = event("Stop", "p1");
    again["stop_hook_active"] = true.into();
    assert_eq!(hook(&ledger, again, Some("1")), None);
    for attended in [Some("0"), Some("yes"), None] {
        assert_eq!(hook(&ledger, event("Stop", "p1"), attended), None);
    }
}

#[test]
fn the_accounts_are_those_of_the_chart_and_the_rules_in_use() {
    let ledger = ledger("accounts");
    let of_prompt = || told(hook(&ledger, event("UserPromptSubmit", "p1"), None));

    // Without those of the calls around the work, and without the accounts above others.
    let provided = of_prompt();
    assert!(provided.contains("feat ("), "{provided}");
    for around in ["session-title", "agent-summary", "compaction", "overhead ("] {
        assert!(!provided.contains(around), "{provided}");
    }

    std::fs::write(&ledger, "").unwrap();
    ran(&ledger, &["chart", "copy", "mine"], b"", None);
    ran(&ledger, &["chart", "add", "review"], b"", None);
    ran(&ledger, &["chart", "add", "gone"], b"", None);
    assert!(of_prompt().contains("gone"));
    ran(&ledger, &["chart", "retire", "gone"], b"", None);
    let changed = of_prompt();
    assert!(changed.contains("review"), "{changed}");
    assert!(!changed.contains("gone"), "{changed}");

    // The description of the tool names the same.
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} });
    let out = ran(&ledger, &["mcp"], format!("{list}\n").as_bytes(), None);
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let described = answer["result"]["tools"][0]["description"]
        .as_str()
        .unwrap();
    let (_, accounts) = changed.split_once("Accounts: ").unwrap();
    for account in accounts.trim_end_matches('.').split("; ") {
        assert!(described.contains(account), "{account}: {described}");
    }
    assert!(!described.contains("session-title"), "{described}");

    let rules = ledger.with_file_name("rules.json");
    let text = r#"[{"name":"t","purpose":"generate_session_title","account":"review"}]"#;
    std::fs::write(&rules, text).unwrap();
    ran(
        &ledger,
        &["rules", "set", rules.to_str().unwrap()],
        b"",
        None,
    );
    let ruled = of_prompt();
    assert!(!ruled.contains("review"), "{ruled}");
}

#[test]
fn accounts_that_are_all_of_the_calls_around_the_work_are_offered() {
    let ledger = ledger("around");
    std::fs::write(&ledger, "").unwrap();
    ran(&ledger, &["chart", "new", "mine"], b"", None);
    ran(&ledger, &["chart", "add", "above"], b"", None);
    let under = ["chart", "add", "titles", "--under", "above"];
    ran(&ledger, &under, b"", None);
    let rules = ledger.with_file_name("rules.json");
    let text = r#"[{"name":"t","purpose":"generate_session_title","account":"titles"}]"#;
    std::fs::write(&rules, text).unwrap();
    let set = ["rules", "set", rules.to_str().unwrap()];
    ran(&ledger, &set, b"", None);
    let told = told(hook(&ledger, event("UserPromptSubmit", "p1"), None));
    let (_, accounts) = told.split_once("Accounts: ").unwrap();
    let mut accounts: Vec<&str> = accounts.trim_end_matches('.').split("; ").collect();
    accounts.sort();
    assert_eq!(accounts, ["above", "titles"]);
}

/// The most characters Claude Code takes from a hook.
const LIMIT: usize = 10_000;

#[test]
fn a_long_chart_is_told_by_its_names_and_a_longer_one_not_at_all() {
    let ledger = ledger("long");
    std::fs::write(&ledger, "").unwrap();
    ran(&ledger, &["chart", "new", "mine"], b"", None);
    let of_prompt = || told(hook(&ledger, event("UserPromptSubmit", "p1"), None));
    let mut added = 0;
    let mut add = |wide: usize| {
        let name = format!("{added:0>wide$}");
        let described = "d".repeat(200);
        let args = ["chart", "add", &name, "--description", &described];
        ran(&ledger, &args, b"", None);
        added += 1;
        name
    };

    let first = add(10);
    assert!(of_prompt().contains(&format!("{first} (ddd")));
    for _ in 0..LIMIT / 200 {
        add(10);
    }
    let named = of_prompt();
    assert!(named.contains(&first) && !named.contains("ddd"), "{named}");
    assert!(named.chars().count() <= LIMIT);

    for _ in 0..LIMIT / 200 {
        add(200);
    }
    let told = of_prompt();
    assert!(!told.contains(&first), "{told}");
    assert!(told.contains("The tool names the accounts."), "{told}");
}

#[test]
fn no_file_is_made_outside_the_marks() {
    let ledger = ledger("outside");
    let beside = || std::fs::read_dir(ledger.parent().unwrap()).unwrap().count();
    let above = ledger.parent().unwrap().with_file_name("hook_escaped");
    let _ = std::fs::remove_file(&above);
    for session in ["../escaped", "../../hook_escaped", above.to_str().unwrap()] {
        let mut label = labelled("p1", json!({ "account": "fix" }));
        label["session_id"] = session.into();
        assert_eq!(hook(&ledger, label, None), None);
        let mut stop = event("Stop", "p1");
        stop["session_id"] = session.into();
        assert_eq!(hook(&ledger, stop, Some("1")), None, "{session}");
    }
    assert_eq!(beside(), 0);
    assert!(!above.exists());

    // With the directory of the marks there, a path could lead out of it.
    hook(&ledger, labelled("p1", json!({ "account": "fix" })), None);
    let mut label = labelled("p1", json!({ "account": "fix" }));
    label["session_id"] = "../escaped".into();
    hook(&ledger, label, None);
    assert_eq!(beside(), 1);
}

#[test]
fn an_old_mark_is_cleared_and_no_other() {
    let ledger = ledger("cleared");
    let marks = ledger.with_file_name("ledger.jsonl.hook");
    std::fs::create_dir(&marks).unwrap();
    let day = Duration::from_secs(24 * 60 * 60);
    for (name, days) in [("old", 31), ("recent", 29), ("no.mark", 31)] {
        let file = std::fs::File::create(marks.join(name)).unwrap();
        file.set_modified(SystemTime::now() - day * days).unwrap();
    }
    hook(&ledger, labelled("p1", json!({ "account": "fix" })), None);
    let there = |name: &str| marks.join(name).exists();
    assert!(!there("old"));
    assert!(there("recent") && there("no.mark") && there("session-a"));
}
