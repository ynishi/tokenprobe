//! The tool `label` as an agent reaches it, over standard input and output.

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// The place of a ledger that is not there yet.
fn ledger(test: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mcp_{test}"));
    let _ = std::fs::remove_dir_all(&directory);
    directory.join("made").join("ledger.jsonl")
}

/// What the server answers to these bytes, a value for each line.
fn served(ledger: &Path, input: &[u8]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .arg("--ledger")
        .arg(ledger)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let lines = String::from_utf8(out.stdout).unwrap();
    lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn request(id: u32, method: &str, params: Value) -> String {
    format!(
        "{}\n",
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    )
}

fn call(arguments: Value) -> String {
    let meta = json!({ "claudecode/toolUseId": "toolu_1" });
    let params = json!({ "name": "label", "arguments": arguments, "_meta": meta });
    request(1, "tools/call", params)
}

/// Whether the call was done, and what it says.
fn labelled(ledger: &Path, arguments: Value) -> (bool, String) {
    let answers = served(ledger, call(arguments).as_bytes());
    let result = &answers[0]["result"];
    let text = result["content"][0]["text"].as_str().unwrap();
    (result["isError"] == false, text.to_string())
}

fn described(ledger: &Path) -> String {
    let answers = served(ledger, request(1, "tools/list", json!({})).as_bytes());
    let description = &answers[0]["result"]["tools"][0]["description"];
    description.as_str().unwrap().to_string()
}

#[test]
fn without_a_ledger_the_provided_accounts_are_offered_and_a_label_makes_it_and_waits() {
    let ledger = ledger("first");
    let description = described(&ledger);
    assert!(
        description.contains("Accounts: ") && description.contains("fix (A defect put right)"),
        "{description}"
    );
    let store = common::store(&ledger);
    assert!(!store.path().exists());
    let (done, said) = labelled(&ledger, json!({ "account": "fix", "tags": ["#issue:1"] }));
    assert!(done, "{said}");
    assert_eq!(said, "labels: 2 new, 0 held already");
    let (done, said) = labelled(&ledger, json!({ "agent": "a1", "account": "docs" }));
    assert!(done, "{said}");
    assert!(store.path().join("label.db").is_file());
    // The file of before is never made, and the calls were not asked for.
    assert!(!ledger.exists() && !store.path().join("call.db").exists());
}

#[test]
fn a_label_is_given_though_the_calls_cannot_be_read() {
    let ledger = ledger("calls_damaged");
    let store = common::store(&ledger);
    std::fs::create_dir_all(store.path()).unwrap();
    let calls = store.path().join("call.db");
    std::fs::write(
        &calls,
        "no database, and long enough to be read as one ".repeat(99),
    )
    .unwrap();
    assert!(described(&ledger).contains("Accounts: "));
    let (done, said) = labelled(&ledger, json!({ "account": "fix" }));
    assert!(done, "{said}");
    assert_eq!(said, "labels: 1 new, 0 held already");
}

#[cfg(unix)]
#[test]
fn what_is_made_for_the_ledger_is_the_owners_alone() {
    use std::os::unix::fs::PermissionsExt;

    let ledger = ledger("permissions");
    let (done, said) = labelled(&ledger, json!({ "tags": ["#a"] }));
    assert!(done, "{said}");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let store = common::store(&ledger);
    let labels = store.path().join("label.db");
    let made = ledger.parent().unwrap();
    assert_eq!(mode(&labels), 0o600);
    assert_eq!(mode(store.path()), 0o700);
    assert_eq!(mode(made), 0o700);
    assert_eq!(mode(made.parent().unwrap()), 0o700);

    // What is there keeps what it has.
    std::fs::set_permissions(&labels, std::fs::Permissions::from_mode(0o640)).unwrap();
    let (done, said) = labelled(&ledger, json!({ "tags": ["#b"] }));
    assert!(done, "{said}");
    assert_eq!(mode(&labels), 0o640);
}

#[cfg(unix)]
#[test]
fn a_ledger_that_cannot_be_read_is_said_with_why() {
    let ledger = ledger("unreadable");
    // A file where the directory of the ledger would be.
    let made = ledger.parent().unwrap();
    std::fs::create_dir_all(made.parent().unwrap()).unwrap();
    std::fs::write(made, "").unwrap();
    let description = described(&ledger);
    assert!(description.contains("Not a directory"), "{description}");
    assert!(!description.contains("no account yet"), "{description}");
    let (done, said) = labelled(&ledger, json!({ "account": "fix" }));
    let file = common::store(&ledger).path().join("chart.db");
    let why = format!("reading {} failed: Not a directory", file.display());
    assert!(!done && said.contains(&why), "{said}");
}

#[test]
fn a_line_that_is_not_utf_8_is_answered_and_the_next_one_is_read() {
    let ledger = ledger("bytes");
    let mut input = b"\xff\xfe\n".to_vec();
    input.extend(request(2, "ping", json!({})).into_bytes());
    let answers = served(&ledger, &input);
    assert_eq!(answers[0]["error"]["code"], -32700);
    assert_eq!(answers[1]["id"], 2);
    assert_eq!(answers.len(), 2);
}

#[test]
fn an_argument_that_cannot_be_taken_is_named_in_the_result() {
    let ledger = ledger("arguments");
    for (arguments, name) in [
        (json!({ "agent": "" }), "agent: "),
        (json!({ "account": " " }), "account: "),
        (json!({ "tags": [""] }), "tags: "),
        (json!({ "no_tags": ["a b"] }), "no_tags: "),
        (json!({ "tags": "a" }), "tags: "),
        (json!({ "acount": "fix" }), "acount"),
    ] {
        let (done, said) = labelled(&ledger, arguments.clone());
        assert!(!done && said.contains(name), "{arguments}: {said}");
    }
}

#[test]
fn an_id_of_the_tool_call_that_cannot_be_used_is_told_from_one_that_is_not_sent() {
    let ledger = ledger("tool_call");
    let member = "claudecode/toolUseId";
    let none = "the client sent no id of this tool call";
    let no_text = format!("{member}: the id of this tool call is not a text");
    let no_word = format!("{member}: it is empty");
    for (meta, why) in [
        (json!({}), none),
        (json!({ member: null }), none),
        (json!({ member: 1 }), no_text.as_str()),
        (json!({ member: "" }), no_word.as_str()),
    ] {
        let params = json!({ "name": "label", "arguments": { "account": "fix" }, "_meta": meta });
        let answers = served(&ledger, request(1, "tools/call", params).as_bytes());
        let result = &answers[0]["result"];
        let said = result["content"][0]["text"].as_str().unwrap();
        assert!(
            result["isError"] == true && said.starts_with(why),
            "{meta}: {said}"
        );
    }
    assert!(!common::store(&ledger).path().exists());
}

#[test]
fn a_tag_given_and_taken_back_at_once_is_refused() {
    let ledger = ledger("both");
    let (done, said) = labelled(&ledger, json!({ "tags": ["#a"], "no_tags": ["a"] }));
    assert!(!done && said.contains("#a"), "{said}");
    assert!(!common::store(&ledger).path().exists());
}
