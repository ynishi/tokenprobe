//! `tokenprobe chart` and `tokenprobe account`, run as a program over a ledger
//! made by importing the core's synthetic fixtures with the command itself: what
//! a person does with a chart of accounts, and what the calls labelled with its
//! accounts are read as afterwards (REQ-41, REQ-42, REQ-61; ADR-147).
#![cfg(feature = "cli")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod provided;

const SESSION: &str = "a5000000-0000-4000-8000-000000000000";
const ME: [&str; 2] = ["--writer", "me"];

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("chart")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    fs::canonicalize(&dir).expect("the directory has a path")
}

/// A ledger with the calls of two sessions.
struct World {
    dir: PathBuf,
    ledger: PathBuf,
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl World {
    fn new(name: &str) -> World {
        let dir = fresh_dir(name);
        let world = World {
            ledger: dir.join("ledger"),
            dir,
        };
        world.import();
        world
    }

    /// Another ledger beside this one, with the same calls.
    fn beside(&self) -> World {
        let world = World {
            dir: self.dir.clone(),
            ledger: self.dir.join("beside"),
        };
        world.import();
        world
    }

    fn import(&self) {
        let sessions = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tokenprobe-core/tests/fixtures/claude_code/two_sessions"
        );
        self.json(&["import", sessions]);
    }

    fn run(&self, arguments: &[&str]) -> Run {
        let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
            .arg("--ledger")
            .arg(&self.ledger)
            .args(arguments)
            .env_remove("TOKENPROBE_LEDGER")
            .output()
            .expect("the program runs");
        Run {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("text"),
            stderr: String::from_utf8(output.stderr).expect("text"),
        }
    }

    /// What the command prints when it succeeds.
    fn text(&self, arguments: &[&str]) -> String {
        let run = self.run(arguments);
        assert_eq!(run.code, Some(0), "{arguments:?}: {}", run.stderr);
        run.stdout
    }

    fn json(&self, arguments: &[&str]) -> Value {
        let mut all = vec!["--json"];
        all.extend_from_slice(arguments);
        serde_json::from_str(&self.text(&all)).expect("one JSON document")
    }

    /// The same, by a writer.
    fn by_me(&self, arguments: &[&str]) -> Value {
        self.json(&[arguments, &ME[..]].concat())
    }

    fn refused(&self, arguments: &[&str]) -> String {
        let run = self.run(arguments);
        assert_eq!(run.code, Some(2), "{arguments:?}: {}", run.stdout);
        assert_eq!(run.stdout, "", "{arguments:?}");
        run.stderr
    }

    /// The `class` of the calls of the labelled session under `source`: one,
    /// since every call of it is told by the label.
    fn class(&self, source: [&str; 2]) -> Value {
        let text = self.text(&["classes", source[0], source[1], "--sorted"]);
        let mut classes: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("JSON"))
            .filter(|line| line["session"] == SESSION && line["kind"] == "sorted_entry")
            .map(|line| line["class"].clone())
            .collect();
        classes.dedup();
        assert_eq!(classes.len(), 1, "{classes:?}");
        classes.remove(0)
    }

    fn account(&self, name: &str) -> String {
        self.json(&["account", "show", name])["account"]["id"]
            .as_str()
            .expect("an id")
            .to_owned()
    }

    fn file(&self, name: &str, text: &str) -> String {
        let path = self.dir.join(name);
        fs::write(&path, text).expect("written");
        path.to_str().expect("text").to_owned()
    }

    /// How many files the ledger keeps under `directory`.
    fn files(&self, directory: &str) -> usize {
        let mut pending = vec![self.ledger.join(directory)];
        let mut count = 0;
        while let Some(at) = pending.pop() {
            for entry in fs::read_dir(at).into_iter().flatten() {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    count += 1;
                }
            }
        }
        count
    }
}

const TEMPLATE: [&str; 2] = ["--template", "conventional"];

#[test]
fn a_ledger_uses_the_provided_chart_until_another_is_chosen() {
    let world = World::new("used");
    let list = world.json(&["chart", "list"]);
    assert_eq!(list["charts"].as_array().map(Vec::len), Some(1));
    assert_eq!(list["charts"][0]["id"], provided::chart());
    assert_eq!(list["charts"][0]["used"], true);
    // Looking writes nothing.
    assert_eq!(world.files("charts") + world.files("workspace"), 0);

    let made = world.by_me(&["chart", "derive", "mine"]);
    assert_eq!(made["used"], false);
    assert_eq!(made["says"], "written");
    assert_eq!(made["chart"]["origin"]["chart"], provided::chart());
    assert_eq!(made["versions"].as_array().map(Vec::len), Some(1));
    assert_eq!(made["versions"][0]["writer"], "me");

    let chosen = world.by_me(&["chart", "use", "mine"]);
    assert_eq!(chosen["used"], true);
    assert_eq!(chosen["versions"], json!([]));
    let list = world.json(&["chart", "list"]);
    assert_eq!(list["charts"][0]["used"], false);
    assert_eq!(list["charts"][1]["name"], "mine");
    assert_eq!(list["charts"][1]["used"], true);
    // Choosing it again keeps nothing more.
    world.by_me(&["chart", "use", "mine"]);
    assert_eq!(world.files("chart_uses"), 1);
}

#[test]
fn a_change_of_the_provided_chart_is_refused_and_says_how_to_copy_it() {
    let world = World::new("provided");
    let change = ["account", "add", "design", "--writer", "me"];
    let line = world.refused(&change);
    let command = format!(
        "tokenprobe chart derive <NAME> --from {} --use --writer <NAME>",
        provided::chart()
    );
    assert!(line.contains(&command), "{line}");
    assert_eq!(world.files("charts"), 0);
    // The command it gives makes the change possible.
    world.by_me(&[
        "chart",
        "derive",
        "mine",
        "--from",
        &provided::chart(),
        "--use",
    ]);
    let changed = world.json(&change);
    assert_eq!(changed["used"], true);
    assert_eq!(
        changed["versions"][0]["changes"][0]["add"]["name"],
        "design"
    );
}

#[test]
fn a_label_follows_its_account_through_a_rename_and_a_merge() {
    let world = World::new("follows");
    world.by_me(&["chart", "derive", "mine", "--use"]);
    world.json(&["label", "--session", SESSION, "feat"]);
    let rules = world.file(
        "rules.json",
        &world.text(&["classes", TEMPLATE[0], TEMPLATE[1], "--print"]),
    );
    let (feat, fix) = (world.account("feat"), world.account("fix"));
    let before = world.class(TEMPLATE);
    assert_eq!(before["account"], feat);
    assert_eq!(before["name"], "feat");

    // Renamed, it is the same account, under the rules written before and under
    // the template, which reads the name the session was labelled with.
    world.by_me(&["account", "rename", "feat", "feature"]);
    for source in [TEMPLATE, ["--rules", &rules]] {
        let class = world.class(source);
        assert_eq!(class["account"], feat, "{source:?}");
        assert_eq!(class["name"], "feature", "{source:?}");
        assert_eq!(class["merged_from"], Value::Null, "{source:?}");
    }

    // Merged, it is read as the other, and the first is named beside it.
    world.by_me(&["account", "merge", "feature", "fix"]);
    let class = world.class(["--rules", &rules]);
    assert_eq!(class["account"], fix);
    assert_eq!(
        class["merged_from"],
        json!({"account": feat, "name": "feature"})
    );
    let shown = world.json(&["account", "show", "feature"]);
    assert_eq!(shown["account"]["state"], "merged");
    assert_eq!(shown["read_as"]["id"], fix);
}

#[test]
fn a_retired_account_is_given_by_no_rule_and_stays_with_what_was_labelled_with_it() {
    let world = World::new("retired");
    world.by_me(&["chart", "derive", "mine", "--use"]);
    let rules = world.file(
        "rules.json",
        &world.text(&["classes", TEMPLATE[0], TEMPLATE[1], "--print"]),
    );
    world.by_me(&["account", "retire", "planning"]);
    world.json(&["label", "--session", SESSION, "planning"]);
    let line = world.refused(&["classes", "--rules", &rules, "--sorted"]);
    assert!(
        line.contains("rules[") && line.contains("planning"),
        "{line}"
    );
    // The template of the chart as it is now gives it to no agent, and a session
    // labelled with it by hand keeps it (REQ-51).
    let text = world.text(&["classes", TEMPLATE[0], TEMPLATE[1], "--print"]);
    assert!(!text.contains(r#""agent": "Plan""#), "{text}");
    assert_eq!(world.class(TEMPLATE)["account"], world.account("planning"));
    let shown = world.json(&["account", "show", "planning"]);
    assert_eq!(shown["account"]["state"], "retired");
}

#[test]
fn a_chart_exported_and_imported_twice_is_there_once_with_its_ids() {
    let world = World::new("shared");
    world.by_me(&["chart", "derive", "mine", "--use"]);
    let first = world.text(&["chart", "export"]);
    world.by_me(&[
        "account", "add", "design", "--under", "work", "--tag", "direct",
    ]);
    let second = world.text(&["chart", "export", "mine"]);
    let (first, second) = (world.file("1.json", &first), world.file("2.json", &second));

    let other = world.beside();
    let versions = |run: Value| run["versions"].as_array().map(Vec::len);
    assert_eq!(versions(other.json(&["chart", "import", &first])), Some(1));
    // Only what is new is written, and nothing the second time.
    assert_eq!(versions(other.json(&["chart", "import", &second])), Some(1));
    assert_eq!(versions(other.json(&["chart", "import", &second])), Some(0));
    assert_eq!(versions(other.json(&["chart", "import", &first])), Some(0));
    assert_eq!(
        other.text(&["chart", "export", "mine"]),
        world.text(&["chart", "export", "mine"])
    );
    let list = other.json(&["chart", "list"]);
    assert_eq!(list["charts"].as_array().map(Vec::len), Some(2));
    assert_eq!(list["charts"][1]["used"], false);
    // It is used there as it is, and changed only where it is owned.
    let line = other.refused(&[
        "account", "retire", "fix", "--chart", "mine", "--writer", "me",
    ]);
    assert!(line.contains("tokenprobe chart derive"), "{line}");
    // The ledger does not use it, so the command it gives does not either.
    assert!(!line.contains("--use"), "{line}");

    // Rules of a chart the ledger does not use are read against it, and told.
    let rules = world.text(&["classes", TEMPLATE[0], TEMPLATE[1], "--print"]);
    let rules = world.file("rules.json", &rules);
    let run = other.run(&["classes", "--rules", &rules, "--sorted"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(
        run.stderr.contains("the rules name the chart"),
        "{}",
        run.stderr
    );
}

#[test]
fn a_file_of_changes_is_one_version_or_nothing() {
    let world = World::new("apply");
    world.by_me(&["chart", "new", "mine", "--use"]);
    let lines = concat!(
        r#"{"add":{"name":"work","tags":["direct"]}}"#,
        "\n",
        r#"{"add":{"name":"design","parent":"work","description":"deciding what to build"}}"#,
        "\n",
        r#"{"tag":{"account":"design","add":["direct","review"]}}"#,
        "\n",
    );
    let good = world.file("good.jsonl", lines);
    let bad = world.file(
        "bad.jsonl",
        &format!("{lines}{}\n", r#"{"retire":{"account":"nothing"}}"#),
    );
    let line = world.refused(&["chart", "apply", &bad, "--writer", "me"]);
    assert!(line.contains("no account named \"nothing\""), "{line}");
    assert_eq!(world.files("charts"), 1);

    let version = |list: &Value| list["charts"][1]["version"].clone();
    let before = version(&world.json(&["chart", "list"]));
    let tried = world.by_me(&["chart", "apply", &good, "--dry-run"]);
    assert_eq!(tried["chart"]["version"], before);
    assert_eq!(tried["says"], "tried");
    assert_eq!(
        tried["versions"][0]["changes"].as_array().map(Vec::len),
        Some(3)
    );
    assert_eq!(world.files("charts"), 1);

    let run = world.text(&["chart", "apply", &good, "--writer", "me"]);
    for said in [
        "add work (",
        " under work: deciding what to build",
        "tags of design: [direct, review]",
    ] {
        assert!(run.contains(said), "{said}: {run}");
    }
    assert_eq!(world.files("charts"), 2);
    let log = world.json(&["chart", "log"]);
    assert_eq!(log["says"], "held");
    assert_eq!(log["versions"].as_array().map(Vec::len), Some(2));
}

#[test]
fn a_name_that_is_not_there_is_told_without_blaming_the_ledger() {
    let world = World::new("not_there");
    for (arguments, about) in [
        (
            ["account", "show", "nothing"],
            "tokenprobe: the chart has no account named \"nothing\"",
        ),
        (
            ["account", "list", "--chart=nope"],
            "tokenprobe: the ledger has no chart named \"nope\"",
        ),
    ] {
        let line = world.refused(&arguments);
        assert!(line.starts_with(about), "{line}");
    }
}

#[test]
fn a_change_that_changes_nothing_is_refused() {
    let world = World::new("nothing");
    world.by_me(&["chart", "derive", "mine", "--use"]);
    let line = world.refused(&["account", "tag", "fix", "--add", "direct", "--writer", "me"]);
    assert!(line.contains("changes nothing"), "{line}");
    assert_eq!(world.files("charts"), 1);
}

#[test]
fn a_copy_whose_source_the_ledger_lacks_says_what_its_template_leaves_out() {
    let world = World::new("cut");
    world.by_me(&["chart", "derive", "mine"]);
    world.by_me(&["chart", "derive", "ours", "--from", "mine"]);
    let file = world.file("ours.json", &world.text(&["chart", "export", "ours"]));
    let other = world.beside();
    other.json(&["chart", "import", &file]);
    other.by_me(&["chart", "use", "ours"]);
    let run = other.run(&["classes", TEMPLATE[0], TEMPLATE[1], "--print"]);
    assert_eq!(run.code, Some(0));
    assert!(!run.stdout.contains("Explore"), "{}", run.stdout);
    assert!(
        run.stderr.contains("tokenprobe chart import"),
        "{}",
        run.stderr
    );
}

#[test]
fn the_list_is_a_tree_of_what_is_given_and_with_all_of_everything() {
    let world = World::new("tree");
    world.by_me(&["chart", "derive", "mine", "--use"]);
    world.by_me(&["account", "move", "test", "--under", "fix"]);
    world.by_me(&["account", "describe", "fix", "making right what is wrong"]);
    world.by_me(&[
        "account", "tag", "fix", "--add", "urgent", "--remove", "direct",
    ]);
    world.by_me(&["account", "retire", "chore"]);
    let text = world.text(&["account", "list"]);
    let fix = world.account("fix");
    assert!(
        text.contains(&format!(
            "\n  fix ({fix}) [urgent]: making right what is wrong\n    test ("
        )),
        "{text}"
    );
    assert!(!text.contains("chore"), "{text}");
    let names = |arguments: &[&str]| -> Vec<Value> {
        world.json(arguments)["chart"]["accounts"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|account| json!([account["name"], account["state"]]))
            .collect()
    };
    let active = names(&["account", "list"]);
    let all = names(&["account", "list", "--all"]);
    assert_eq!(active.len() + 1, all.len());
    assert!(all.contains(&json!(["chore", "retired"])));
    world.by_me(&["account", "restore", "chore"]);
    world.by_me(&["account", "move", "chore", "--top"]);
    world.by_me(&["account", "describe", "fix", "--clear"]);
    let shown = world.json(&["account", "show", "chore"]);
    assert_eq!(shown["path"], json!(["chore"]));
    assert_eq!(
        world.json(&["account", "show", &fix])["account"]["description"],
        Value::Null
    );
}

#[test]
fn what_is_given_is_checked_before_the_ledger_is_looked_for() {
    let dir = fresh_dir("words");
    let world = World {
        ledger: dir.join("none"),
        dir,
    };
    let bad = world.file("bad.json", "[]");
    let cases: [(&[&str], &str); 6] = [
        (&["chart", "import", &bad], "has the wrong form"),
        (
            &["chart", "apply", &bad, "--writer", "me"],
            "line 1 is not a change",
        ),
        (
            &["chart", "new", "", "--writer", "me"],
            "the name of the chart is not valid",
        ),
        (
            &["chart", "use", "mine", "--writer", ""],
            "--writer is not valid",
        ),
        (&["account", "show", ""], "the account is not valid"),
        (
            &["account", "add", "a", "--tag", "", "--writer", "me"],
            "the tag is not valid",
        ),
    ];
    for (arguments, about) in cases {
        let line = world.refused(arguments);
        assert!(line.contains(about), "{arguments:?}: {line}");
    }
    for arguments in [&["chart", "list"][..], &["account", "list"]] {
        let line = world.refused(arguments);
        assert!(line.contains("is not a ledger"), "{arguments:?}: {line}");
    }
    assert!(!world.ledger.exists());
    // Who makes a version is always said (REQ-61), and one of the choices given.
    for arguments in [
        &["account", "retire", "fix"][..],
        &["account", "move", "fix", "--writer", "me"],
        &["account", "tag", "fix", "--writer", "me"],
        &["account", "describe", "fix", "--writer", "me"],
        &[
            "account", "describe", "fix", "text", "--clear", "--writer", "me",
        ],
    ] {
        let line = world.refused(arguments);
        assert!(line.contains("Usage"), "{arguments:?}: {line}");
    }
}
