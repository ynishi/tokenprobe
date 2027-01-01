//! The command from the session records to the rows.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{RECORDS as FIXTURES, old_lines};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// The calls of the fixture `two_prompts` as a ledger was before the files, written by the last
/// build that wrote one: a line.
const OLD: &str = include_str!("ledgers/two_prompts.jsonl");

struct Shelf {
    ledger: PathBuf,
}

impl Shelf {
    /// A ledger that is not there yet.
    fn empty(test: &str) -> Shelf {
        let ledger = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}.jsonl"));
        common::cleared(&ledger);
        let shelf = Shelf { ledger };
        let _ = std::fs::remove_dir_all(shelf.home());
        shelf
    }

    /// The home directory of the one who runs the commands, with settings of its own.
    fn home(&self) -> PathBuf {
        self.ledger.with_extension("home")
    }

    fn set(&self, settings: &str) {
        let place = if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else {
            ".config"
        };
        let place = self.home().join(place).join("tokenprobe");
        std::fs::create_dir_all(&place).unwrap();
        std::fs::write(place.join("settings.toml"), settings).unwrap();
    }

    /// A ledger of the calls of a fixture.
    fn of(test: &str, fixture: &str) -> Shelf {
        let shelf = Shelf::empty(test);
        shelf.ok(&["import", &format!("{FIXTURES}/{fixture}")]);
        shelf
    }

    /// A ledger as it was before the files, of these lines.
    fn old(test: &str, lines: &str) -> Shelf {
        let shelf = Shelf::empty(test);
        std::fs::write(&shelf.ledger, lines).unwrap();
        shelf
    }

    /// Everything the ledger holds.
    fn kept(&self) -> String {
        common::kept(&self.ledger)
    }

    /// The bytes of its files.
    fn bytes(&self) -> String {
        common::bytes(&self.ledger)
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
        command
            .env("HOME", self.home())
            .env_remove("XDG_CONFIG_HOME")
            .arg("--ledger")
            .arg(&self.ledger)
            .args(args)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn refused(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(!out.status.success(), "{args:?} was not refused");
        String::from_utf8(out.stderr).unwrap()
    }

    fn rows(&self) -> Vec<Value> {
        let text = self.ok(&["rows"]);
        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let (first, rest) = lines.split_first().unwrap();
        let (last, rows) = rest.split_last().unwrap();
        assert_eq!(first["tokenprobe_rows"]["version"], 1);
        let of = |kind: &str| rows.iter().filter(|row| row["row"] == kind).count();
        assert_eq!(last["end"]["calls"], of("call"));
        assert_eq!(last["end"]["tool_calls"], rows.len() - of("call"));
        // Claude Code offers all a row can tell, so none of its rows names what is not offered.
        assert!(rows.iter().all(|row| row.get("not_offered").is_none()));
        let calls = rows.iter().filter(|row| row["row"] == "call");
        calls.cloned().collect()
    }
}

fn output_of<'a>(rows: impl IntoIterator<Item = &'a Value>) -> u64 {
    rows.into_iter()
        .map(|row| row["tokens"]["output"].as_u64().unwrap())
        .sum()
}

fn has_tag(row: &Value, tag: &str) -> bool {
    row["tags"]
        .as_array()
        .unwrap()
        .iter()
        .any(|has| has["tag"] == tag)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

#[test]
fn an_import_done_again_adds_nothing() {
    let shelf = Shelf::of("again", "two_prompts");
    let (before, kept) = (shelf.rows(), shelf.kept());
    assert!(!before.is_empty());
    let said = shelf.ok(&["import", &format!("{FIXTURES}/two_prompts")]);
    assert!(said.starts_with("calls: 0 new"), "{said}");
    assert_eq!(shelf.kept(), kept);
}

#[test]
fn rows_are_gathered_by_commit_and_by_group_after_they_were_labelled() {
    let shelf = Shelf::of("gather", "two_prompts");
    shelf.ok(&["chart", "new", "own"]);
    shelf.ok(&["chart", "add", "work"]);
    shelf.ok(&["chart", "add", "fix", "--under", "work", "--tag", "#direct"]);
    let rows = shelf.rows();
    assert!(
        rows.iter()
            .all(|row| row["account"]["unlabelled"] == "not_covered")
    );

    let first = rows.iter().find(|row| row["prompt"].is_string()).unwrap();
    let prompt = text(&first["prompt"]);
    let of_prompt: Vec<&Value> = rows
        .iter()
        .filter(|row| row["serves"]["prompt"] == prompt)
        .collect();
    assert!(
        of_prompt.len() < rows.len(),
        "the fixture has calls of another prompt"
    );
    let give = [
        "label",
        "--by",
        "me",
        "--prompt",
        prompt,
        "--account",
        "fix",
        "--tag",
        "#commit:a1b2",
    ];
    assert_eq!(shelf.ok(&give), "labels: 2 new, 0 held already\n");
    assert_eq!(shelf.ok(&give), "labels: 0 new, 2 held already\n");
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--session",
        text(&first["session"]),
        "--tag",
        "issue:12",
    ]);

    let labelled = shelf.rows();
    let commit: Vec<&Value> = labelled
        .iter()
        .filter(|row| has_tag(row, "#commit:a1b2"))
        .collect();
    assert_eq!(output_of(commit.iter().copied()), output_of(of_prompt));
    for row in commit {
        assert_eq!(row["account"]["path"], serde_json::json!(["work", "fix"]));
        assert_eq!(row["account"]["from"]["on"], "prompt");
        assert!(
            has_tag(row, "#direct"),
            "the tags of the account are the row's"
        );
    }

    // A group is said afterwards and again, and no label is touched.
    shelf.ok(&["group", "set", "v0.2", "#commit:a1b2"]);
    let in_group = |shelf: &Shelf| {
        shelf
            .rows()
            .iter()
            .filter(|row| row["groups"] == serde_json::json!(["v0.2"]))
            .count()
    };
    let few = in_group(&shelf);
    shelf.ok(&["group", "set", "v0.2", "#commit:a1b2", "#issue:12"]);
    assert!(few > 0 && in_group(&shelf) > few);
    assert_eq!(
        output_of(&shelf.rows()),
        output_of(&rows),
        "labelling changes no token"
    );
}

#[test]
fn the_nearest_label_gives_the_account_and_one_taken_back_leaves_the_next() {
    let shelf = Shelf::of("nearest", "two_prompts");
    shelf.ok(&["chart", "new", "own"]);
    for name in ["fix", "docs", "chore"] {
        shelf.ok(&["chart", "add", name]);
    }
    let rows = shelf.rows();
    let row = rows.iter().find(|row| row["prompt"].is_string()).unwrap();
    let (call, prompt, session) = (
        text(&row["call"]),
        text(&row["prompt"]),
        text(&row["session"]),
    );
    let account = |shelf: &Shelf| {
        let rows = shelf.rows();
        rows.iter().find(|row| row["call"] == call).unwrap()["account"]["path"][0].clone()
    };
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--session",
        session,
        "--account",
        "chore",
    ]);
    assert_eq!(account(&shelf), "chore");
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--prompt",
        prompt,
        "--account",
        "docs",
    ]);
    assert_eq!(account(&shelf), "docs");
    shelf.ok(&["label", "--by", "me", "--call", call, "--account", "fix"]);
    assert_eq!(account(&shelf), "fix");
    shelf.ok(&["label", "--by", "me", "--call", call, "--no-account"]);
    assert_eq!(account(&shelf), "docs");
    shelf.ok(&["chart", "merge", "docs", "chore"]);
    assert_eq!(account(&shelf), "chore");
}

/// What was said of a prompt while it was worked on stays its account, whatever is estimated of it or
/// of its call afterwards, until it is put right; and the command says when what it kept does not hold.
#[test]
fn an_estimate_takes_no_place_of_a_record_and_a_correction_does() {
    let shelf = Shelf::of("estimate", "two_prompts");
    let rows = shelf.rows();
    let row = rows.iter().find(|row| row["run"] == "main").unwrap();
    let (call, prompt) = (text(&row["call"]), text(&row["prompt"]));
    let account = || {
        let row = call_row(&shelf, call);
        let account = &row["account"];
        let name = account["path"].as_array().unwrap().last().unwrap().clone();
        (name, account["from"]["corrects"].clone())
    };
    let label = |on: &[&str], more: &[&str]| {
        let out = shelf.run(&[&["label", "--by", "me"], on, more].concat());
        assert!(out.status.success(), "{out:?}");
        assert!(out.stdout.starts_with(b"labels: 1 new"), "{out:?}");
        String::from_utf8(out.stderr).unwrap()
    };
    let (of_prompt, of_call) = (["--prompt", prompt], ["--call", call]);
    assert_eq!(label(&of_prompt, &["--account", "feat", "--record"]), "");
    let said = label(&of_prompt, &["--account", "fix"]);
    assert!(
        said.contains("does not hold on 1 ")
            && said.contains("--correct")
            && said.contains("--tag"),
        "{said}"
    );
    label(&of_call, &["--account", "docs"]);
    label(&of_prompt, &["--no-account"]);
    assert_eq!(account(), (json!("feat"), Value::Null));

    let right = ["--account", "fix", "--correct"];
    assert_eq!(label(&of_prompt, &right), "");
    assert_eq!(account(), (json!("fix"), json!(true)));

    for (more, why) in [
        (
            &["--account", "fix", "--correct", "--record"][..],
            "--record",
        ),
        (&["--tag", "a", "--correct"], "--account"),
    ] {
        let said = shelf.refused(&[&["label", "--by", "me"], &of_prompt[..], more].concat());
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn a_batch_is_kept_whole_or_refused_whole() {
    let shelf = Shelf::of("batch", "two_prompts");
    let kept = shelf.kept();
    let rows = shelf.rows();
    let call = text(&rows[0]["call"]);
    let said = shelf.refused(&[
        "label",
        "--by",
        "me",
        "--call",
        call,
        "--tag",
        "a",
        "--account",
        "fxi",
    ]);
    assert!(
        said.contains("has no account named fxi; it has: ") && said.contains("nothing was kept"),
        "{said}"
    );
    assert_eq!(shelf.kept(), kept);
}

/// ADR-153 as it is amended: an id nothing told of is no reason to refuse a label.
#[test]
fn a_label_on_a_call_nothing_told_of_is_kept_and_said_to_wait() {
    let shelf = Shelf::of("unheard", "two_prompts");
    let rows = shelf.rows();
    let call = text(&rows[0]["call"]);
    let label = |more: &[&str]| {
        let out = shelf.run(&[&["label", "--by", "me", "--tag", "a"], more].concat());
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stderr).unwrap()
    };
    let said = label(&["--call", call, "--call", "none"]);
    assert!(
        said.contains("nothing told of these calls yet") && said.trim_end().ends_with(": none"),
        "{said}"
    );
    assert!(has_tag(&call_row(&shelf, call), "#a"));
    assert_eq!(end_of(&shelf)["labels_waiting"], 1);
    // One that is known, and one given while the work happens.
    assert_eq!(label(&["--call", call]), "");
    assert_eq!(label(&["--call", "later", "--record"]), "");
    assert_eq!(end_of(&shelf)["labels_waiting"], 2);
}

#[test]
fn a_label_is_given_though_the_calls_cannot_be_read() {
    let shelf = Shelf::of("calls_damaged", "two_prompts");
    let session = text(&shelf.rows()[0]["session"]).to_string();
    let calls = common::store(&shelf.ledger).path().join("call.db");
    std::fs::write(
        &calls,
        "no database, and long enough to be read as one ".repeat(99),
    )
    .unwrap();
    let given = ["label", "--by", "me", "--session", &session, "--account"];
    let said = shelf.ok(&[&given[..], &["fix"]].concat());
    assert_eq!(said, "labels: 1 new, 0 held already\n");
    // Whether anything told of a call cannot be said then, and the label is kept all the same.
    let out = shelf.run(&["label", "--by", "me", "--call", "r1", "--tag", "a"]);
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("the labels are kept"), "{said}");
    // What needs the calls says which file it is and what to do.
    let said = shelf.refused(&["rows"]);
    assert!(
        said.contains("call.db is damaged") && said.contains("run `import` again"),
        "{said}"
    );
    for file in std::fs::read_dir(calls.parent().unwrap()).unwrap() {
        let file = file.unwrap();
        if file.file_name().to_str().unwrap().starts_with("call.db") {
            std::fs::remove_file(file.path()).unwrap();
        }
    }
    shelf.ok(&["import", &format!("{FIXTURES}/two_prompts")]);
    let path = json!(["work", "fix"]);
    assert!(
        shelf
            .rows()
            .iter()
            .all(|row| row["account"]["path"] == path)
    );
}

#[test]
fn commands_that_write_at_the_same_time_are_all_kept() {
    let shelf = Shelf::of("same_time", "two_prompts");
    std::thread::scope(|scope| {
        for number in 0..8 {
            let shelf = &shelf;
            scope.spawn(move || {
                shelf.ok(&["group", "set", &format!("group{number}"), "#a"]);
                shelf.ok(&["chart", "new", &format!("chart{number}")]);
            });
        }
    });
    assert_eq!(shelf.ok(&["group", "list"]).lines().count(), 8);
    assert_eq!(shelf.ok(&["chart", "all"]).lines().count(), 9);
}

#[test]
fn a_rule_gives_the_account_and_says_what_it_could_not_see() {
    let shelf = Shelf::of("rules", "two_prompts");
    shelf.ok(&["chart", "new", "own"]);
    shelf.ok(&["chart", "add", "title"]);
    shelf.ok(&["chart", "add", "rest"]);
    let rows = shelf.rows();
    let model = text(&rows[0]["model"]);
    let file = shelf.ledger.with_extension("rules.json");
    let rules = |text: String| std::fs::write(&file, text).unwrap();
    rules(format!(
        r#"[{{"name":"all","model":"{model}","account":"rest"}}]"#
    ));
    shelf.ok(&["rules", "set", file.to_str().unwrap()]);
    let same_model = shelf.rows();
    let given = same_model.iter().find(|row| row["model"] == model).unwrap();
    assert_eq!(given["account"]["from"]["rule"], "all");
    // What is listed can be put in place again, and adds nothing then.
    let kept = shelf.kept();
    rules(shelf.ok(&["rules", "list"]));
    shelf.ok(&["rules", "set", file.to_str().unwrap()]);
    assert_eq!(shelf.kept(), kept);

    // A rule that asks nothing would hold of every call.
    rules(r#"[{"name":"u","account":"rest"}]"#.into());
    let refused = shelf.refused(&["rules", "set", file.to_str().unwrap()]);
    assert!(refused.contains("the rule u"), "{refused}");
    assert_eq!(shelf.kept(), kept);

    rules(format!(
        r#"[{{"name":"t","purpose":"title","account":"title"}},{{"name":"u","model":"{model}","account":"rest"}}]"#
    ));
    shelf.ok(&["rules", "set", file.to_str().unwrap()]);
    for row in shelf.rows() {
        assert_eq!(row["account"]["unlabelled"], "not_observed");
        assert_eq!(row["account"]["field"], "purpose");
    }
}

#[test]
fn a_write_cut_off_is_passed_over_and_the_next_takes_its_place() {
    let rows = Shelf::of("torn_whole", "two_prompts").rows();
    let shelf = Shelf::old("torn", &format!("{OLD}{{\"v\":1,\"ent"));
    assert_eq!(shelf.rows(), rows);
    shelf.ok(&["chart", "new", "own"]);
    shelf.ok(&["chart", "add", "fix"]);
    assert_eq!(shelf.ok(&["chart", "list"]), "fix\n");
    assert_eq!(passed_over(&shelf), 0);
}

/// These lines with one of them damaged, the first being one.
fn damaged(lines: &str, line: usize) -> String {
    let mut lines: Vec<&str> = lines.lines().collect();
    lines[line - 1] = "{\"v\":1,\"#ntries\":[]}";
    lines.join("\n") + "\n"
}

/// What the last line of the rows says.
fn end_of(shelf: &Shelf) -> Value {
    let rows = shelf.ok(&["rows"]);
    let end: Value = serde_json::from_str(rows.lines().last().unwrap()).unwrap();
    end["end"].clone()
}

/// How many lines the end of the rows says were passed over.
fn passed_over(shelf: &Shelf) -> u64 {
    end_of(shelf)["passed_over"]["lines"].as_u64().unwrap()
}

/// The id of a number, as the ledger of before has it.
fn id(number: u64) -> String {
    format!("00000000-0000-7000-8000-{number:012x}")
}

/// The accounts `research` and `planning` of the provided chart.
const RESEARCH: &str = "01a2a9b1-359d-79a8-a7bf-ff924cc186ba";
const PLANNING: &str = "01a2a9b1-359e-7d11-b23c-e1d2f0f034ff";

/// A label of the session of the fixture, the first of its slot or one that follows another.
fn old_label(number: u64, says: Value, replaces: Option<u64>) -> Value {
    let mut label = json!({
        "id": id(number), "subject": { "session": "c7000000-0000-4000-8000-000000000000" },
        "says": says, "by": "me", "at_unix_nanos": number, "strength": "estimate",
    });
    if let Some(replaces) = replaces {
        label["replaces"] = id(replaces).into();
    }
    json!({ "label": label })
}

fn given(account: &str) -> Value {
    json!({ "account": {
        "chart": "01a2a9b1-3593-7182-b5dd-99abdc4c3442",
        "version": "01a2a9b1-3594-76be-adf7-fe517dcc9cf4",
        "account": account,
    }})
}

#[test]
fn a_damaged_line_is_named_and_the_labels_after_it_hold() {
    let labels = old_lines(&[
        vec![old_label(1, given(RESEARCH), None)],
        vec![old_label(2, given(PLANNING), Some(1))],
        vec![
            old_label(3, given(RESEARCH), Some(2)),
            old_label(4, json!({ "tag": "kept" }), None),
        ],
    ]);
    let lines = format!("{OLD}{labels}");
    let whole = Shelf::old("damaged_not", &lines);
    let rows = whole.rows();
    let path = json!(["work", "research"]);
    assert!(
        rows.iter()
            .all(|row| row["account"]["path"] == path && has_tag(row, "#kept"))
    );
    assert_eq!(passed_over(&whole), 0);

    // The label in the middle, which the last one follows.
    let shelf = Shelf::old("damaged", &damaged(&lines, 3));
    let session = text(&rows[0]["session"]);
    let label = |more: &[&str]| {
        shelf.ok(&[&["label", "--by", "me", "--session", session], more].concat());
    };
    assert_eq!(shelf.rows(), rows);
    assert_eq!(passed_over(&shelf), 1);
    let said = String::from_utf8(shelf.run(&["rows"]).stderr).unwrap();
    assert_eq!(said.matches("line 3 of the ledger").count(), 1, "{said}");
    label(&["--no-tag", "#kept"]);
    assert!(shelf.rows().iter().all(|row| !has_tag(row, "#kept")));
    label(&["--tag", "#kept"]);
    assert!(shelf.rows().iter().all(|row| has_tag(row, "#kept")));

    // The calls themselves: the labels wait for them, and hold when they are back.
    let shelf = Shelf::old("damaged_calls", &damaged(&lines, 1));
    assert!(shelf.rows().is_empty());
    assert_eq!(end_of(&shelf)["labels_waiting"], 2);
    shelf.ok(&["import", &format!("{FIXTURES}/two_prompts")]);
    let back = shelf.rows();
    assert_eq!(back.len(), rows.len());
    assert!(back.iter().all(|row| has_tag(row, "#kept")));
    let account = |row: &Value| row["account"]["path"].clone();
    assert_eq!(
        back.iter().map(account).collect::<Vec<_>>(),
        rows.iter().map(account).collect::<Vec<_>>()
    );
}

#[test]
fn a_version_of_a_chart_that_follows_a_lost_one_is_passed_over_and_said_to_be() {
    let version = |number: u64, after: Option<u64>, name: &str| {
        json!({ "chart": { "versioned": { "chart": id(1), "version": {
            "id": id(number), "after": after.map(id), "by": "owner", "at_unix_nanos": number,
            "changes": [{ "add": {
                "account": id(number + 10), "name": name, "parent": null, "tags": [],
            } }],
        } } } })
    };
    let lines = old_lines(&[
        vec![
            json!({ "chart": { "opened": { "id": id(1), "name": "own" } } }),
            json!({ "chart": { "used": id(1) } }),
        ],
        vec![version(2, None, "first")],
        vec![version(3, Some(2), "lost")],
        vec![version(4, Some(3), "after")],
    ]);
    let whole = Shelf::old("damaged_chart_not", &lines);
    assert_eq!(whole.ok(&["chart", "list"]), "after\nfirst\nlost\n");
    let shelf = Shelf::old("damaged_chart", &damaged(&lines, 3));
    assert_eq!(shelf.ok(&["chart", "list"]), "first\n");
    assert_eq!(passed_over(&shelf), 2);
    let report = shelf.ok(&["report"]);
    assert!(
        report.contains("  line 4: a version of the chart own does not follow its last one\n"),
        "{report}"
    );
    shelf.ok(&["chart", "add", "again"]);
    assert_eq!(shelf.ok(&["chart", "list"]), "again\nfirst\n");
}

/// The lines of the ledger of before, each as JSON.
fn lines_of(lines: &str) -> Vec<Value> {
    lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn text_of(lines: &[Value]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

#[test]
fn the_version_of_a_line_decides_nothing() {
    let rows = Shelf::of("this_form", "two_prompts").rows();
    let mut lines = lines_of(OLD);
    for version in [1, 2, 3, 4, 5, 6, 7, 99] {
        for line in &mut lines {
            line["v"] = version.into();
        }
        let shelf = Shelf::old(&format!("other_form_{version}"), &text_of(&lines));
        assert_eq!(shelf.rows(), rows, "{version}");
        assert_eq!(passed_over(&shelf), 0, "{version}");
    }

    lines.push(json!({ "v": 8, "facts": {} }));
    let shelf = Shelf::old("other_form", &text_of(&lines));
    assert_eq!(shelf.rows(), rows);
    assert_eq!(passed_over(&shelf), 1);
    let said = shelf.ok(&["import", &format!("{FIXTURES}/two_prompts")]);
    assert!(said.starts_with("calls: 0 new"), "{said}");
}

#[test]
fn a_kind_and_a_member_not_known_cost_no_call() {
    let rows = Shelf::of("newer_not", "two_prompts").rows();
    let mut lines = lines_of(OLD);
    let entries = lines[0]["entries"].as_array_mut().unwrap();
    for entry in entries.iter_mut() {
        if let Some(call) = entry.get_mut("call") {
            call["later_member"] = true.into();
        }
    }
    entries.insert(0, serde_json::json!({ "later_kind": { "of": "it" } }));
    lines.push(serde_json::json!({ "v": 1, "entries": [{ "later_kind": {} }] }));
    let shelf = Shelf::old("newer", &text_of(&lines));

    assert_eq!(shelf.rows(), rows);
    let passed_over = json!({ "lines": 0, "unknown": 2 });
    assert_eq!(end_of(&shelf)["passed_over"], passed_over);
    let report = shelf.ok(&["report"]);
    assert!(
        report.contains("entries of a kind this tokenprobe does not know: 2\n"),
        "{report}"
    );
    let said = String::from_utf8(shelf.run(&["rows"]).stderr).unwrap();
    assert_eq!(said.matches("does not know").count(), 1, "{said}");
    assert!(said.contains("cargo install --locked tokenprobe"), "{said}");
}

/// Records of one response with a commit made and a place it was made in, imported.
fn of_both_lines(test: &str) -> (Shelf, PathBuf) {
    let (shelf, records) = records_of(test);
    let place = r#""sessionId":"s1","gitBranch":"main","cwd":"/srv/demo","#;
    let asked = asking("r1", &["t1"]).replace(r#""sessionId":"s1","#, place);
    write_records(&records, &[asked, result("t1", commit("a1b2c3d"))]);
    import(&shelf, &records);
    (shelf, records)
}

/// What a ledger of before held of these records: the kinds of 0.3.0 on a line, and the others on
/// the next.
fn both_old_lines() -> String {
    old_lines(&[
        vec![
            old_call(),
            json!({ "link": { "asked": { "tool_call": "t1", "call": "r1", "tool": "Bash" } } }),
        ],
        vec![
            json!({ "made": { "tool_call": "t1", "commit": "a1b2c3d", "how": "new" } }),
            json!({ "made_in": { "call": "r1", "branch": "main" } }),
        ],
    ])
}

/// The call of [`asking`] as a ledger of before held it.
fn old_call() -> Value {
    json!({ "call": {
        "path": "record", "id": "r1", "session": "s1", "model": "x",
        "at_unix_nanos": 1_796_169_600_000_000_000_i64,
        "input": 1, "output": 2, "cache_read": 0, "cache_write": 0,
    }})
}

#[test]
fn a_ledger_of_before_is_gone_on_from_and_is_never_changed() {
    let (whole, records) = of_both_lines("two_lines");
    let (rows, made) = (whole.rows(), tool_row(&whole, "t1"));
    let old = both_old_lines();
    let shelf = Shelf::old("two_old_lines", &old);
    // A label comes first, and does not wait for the calls to come in.
    shelf.ok(&[
        "label", "--by", "me", "--record", "--call", "r1", "--tag", "#a",
    ]);
    let store = common::store(&shelf.ledger);
    assert!(!store.path().join("call.db").exists());
    assert!(has_tag(&call_row(&shelf, "r1"), "#a"));
    shelf.ok(&["label", "--by", "me", "--call", "r1", "--no-tag", "#a"]);
    assert_eq!(shelf.rows(), rows);
    assert_eq!(tool_row(&shelf, "t1"), made);

    let kept = shelf.kept();
    let said = import(&shelf, &records);
    assert!(said.starts_with("calls: 0 new"), "{said}");
    assert!(said.contains("links between calls: 0 new\n"), "{said}");
    assert_eq!(shelf.kept(), kept);
    assert_eq!(std::fs::read_to_string(&shelf.ledger).unwrap(), old);

    // What an older program that still runs adds comes in with the next command.
    let later = old_lines(&[vec![json!({ "group": { "name": "late", "tags": ["a"] } })]]);
    std::fs::write(&shelf.ledger, old + &later).unwrap();
    assert_eq!(shelf.ok(&["group", "list"]), "late: #a\n");
}

#[test]
fn an_import_cut_off_between_its_lines_is_made_whole_by_the_next() {
    let (whole, records) = of_both_lines("cut_lines");
    let (rows, made) = (whole.rows(), tool_row(&whole, "t1"));
    let lines = both_old_lines();
    let first = lines.find('\n').unwrap() + 1;
    let half = first + (lines.len() - first) / 2;
    for cut in [half, first] {
        let shelf = Shelf::old(&format!("cut_at_{cut}"), &lines[..cut]);
        assert_eq!(tool_row(&shelf, "t1")["made"], Value::Null);
        let said = import(&shelf, &records);
        assert!(said.starts_with("calls: 0 new"), "{said}");
        assert_eq!(shelf.rows(), rows);
        assert_eq!(tool_row(&shelf, "t1"), made);
        let kept = shelf.kept();
        import(&shelf, &records);
        assert_eq!(shelf.kept(), kept);
    }
}

#[test]
fn a_label_and_prices_are_each_kept_in_a_file_of_their_own() {
    let shelf = Shelf::of("one_file", "two_prompts");
    let session = text(&shelf.rows()[0]["session"]).to_string();
    let files = || -> BTreeSet<String> {
        let files = std::fs::read_dir(common::store(&shelf.ledger).path()).unwrap();
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        names.filter(|name| name.ends_with(".db")).collect()
    };
    let named = |names: &[&str]| -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    };
    assert_eq!(files(), named(&["call.db", "subagent.db"]));
    shelf.ok(&["label", "--by", "me", "--session", &session, "--tag", "#a"]);
    assert_eq!(files(), named(&["call.db", "label.db", "subagent.db"]));
    let file = shelf.ledger.with_extension("prices.json");
    let prices = serde_json::json!({ "basis": "a test", "prices": [{
        "model": "x", "input": "1", "output": "1", "cache_read": "1",
        "cache_write_five_minutes": "1", "cache_write_one_hour": "1",
    }] });
    std::fs::write(&file, prices.to_string()).unwrap();
    shelf.ok(&["prices", "set", "own", file.to_str().unwrap()]);
    let all = ["call.db", "label.db", "price.db", "subagent.db"];
    assert_eq!(files(), named(&all));
}

/// An empty ledger and a directory of records of this test.
fn records_of(test: &str) -> (Shelf, PathBuf) {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&base);
    let records = base.join("records");
    std::fs::create_dir_all(&records).unwrap();
    let ledger = base.join("ledger.jsonl");
    (Shelf { ledger }, records)
}

/// A line of a response of the session `s1` with these blocks.
fn response(request: &str, agent: Option<&str>, content: &str) -> String {
    let agent = agent.map_or_else(String::new, |id| format!(r#""agentId":"{id}","#));
    format!(
        r#"{{"type":"assistant","uuid":"u-{request}","parentUuid":null,"sessionId":"s1",{agent}"requestId":"{request}","timestamp":"2026-12-02T00:00:00Z","message":{{"id":"m-{request}","model":"x","content":[{content}],"usage":{{"input_tokens":1,"output_tokens":2,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}}}}"#
    )
}

fn import(shelf: &Shelf, records: &Path) -> String {
    shelf.ok(&["import", records.to_str().unwrap()])
}

fn tool_calls(shelf: &Shelf) -> Vec<String> {
    let rows = shelf.ok(&["rows"]);
    let rows = rows
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    rows.filter(|row| row["row"] == "tool_call")
        .map(|row| text(&row["tool_call"]).to_string())
        .collect()
}

#[test]
fn an_import_says_how_many_lines_were_no_call() {
    let (shelf, records) = records_of("no_call");
    let without_id = response("r2", None, "").replace(r#""requestId":"r2","#, "");
    let failed = response("r3", None, "")
        .replace(
            r#""type":"assistant","#,
            r#""type":"assistant","isApiErrorMessage":true,"#,
        )
        .replace(
            r#""input_tokens":1,"output_tokens":2"#,
            r#""input_tokens":0,"output_tokens":0"#,
        );
    let lines = [response("r1", None, ""), without_id, failed].join("\n") + "\n";
    std::fs::write(records.join("s1.jsonl"), lines).unwrap();
    let said = import(&shelf, &records);
    assert!(
        said.contains("response lines without an id or a usage, no call: 1\n"),
        "{said}"
    );
    assert!(
        said.contains("lines that answer a failed request, no call: 1\n"),
        "{said}"
    );
    assert!(
        said.contains("files gone before they were read: 0\n"),
        "{said}"
    );
}

#[test]
fn a_block_of_a_form_not_known_costs_no_other_tool_call() {
    let (shelf, records) = records_of("unknown_block");
    let content = r#"{"type":7},"text",{"type":"tool_use","id":"t1","name":"Read"}"#;
    let line = response("r1", None, content).replace(
        r#""sessionId":"s1","#,
        r#""sessionId":"s1","origin":"unknown","#,
    );
    // A content that is neither blocks nor a text.
    let other = response("r2", None, "").replace(r#""content":[]"#, r#""content":7"#);
    assert!(other.contains(r#""content":7"#), "{other}");
    std::fs::write(records.join("s1.jsonl"), format!("{line}\n{other}\n")).unwrap();
    let said = import(&shelf, &records);
    assert!(said.contains("their form not known: 3\n"), "{said}");
    assert_eq!(tool_calls(&shelf), ["t1"]);
}

#[test]
fn tool_calls_are_read_from_the_same_lines_as_the_calls() {
    let (shelf, records) = records_of("same_lines");
    let used = |id: &str| format!(r#"{{"type":"tool_use","id":"{id}","name":"Read"}}"#);
    // A whole line, and a last one still being written.
    let lines = format!(
        "{}\n{}",
        response("r1", None, &used("t1")),
        response("r2", None, &used("t2"))
    );
    std::fs::write(records.join("s1.jsonl"), lines).unwrap();
    let left = response("r3", None, &used("t3")) + "\n";
    std::fs::write(records.join("._s1.jsonl"), left).unwrap();
    import(&shelf, &records);
    assert_eq!(shelf.rows().len(), 1);
    assert_eq!(tool_calls(&shelf), ["t1"]);
}

/// The name of a branch, which is neither kept nor written out.
const BRANCH: &str = "branch-name-7c2a";

/// The line of the result of the tool call, which says it made this commit.
fn result(tool_call: &str, commit: Value) -> String {
    serde_json::json!({
        "type": "user", "uuid": format!("r-{tool_call}"), "parentUuid": null, "sessionId": "s1",
        "toolUseResult": {
            "stdout": BRANCH,
            "gitOperation": { "commit": commit, "branch": { "action": "merged", "ref": BRANCH } },
        },
        "message": { "content": [
            { "type": "tool_result", "tool_use_id": tool_call, "content": BRANCH },
        ] },
    })
    .to_string()
}

fn commit(hash: &str) -> Value {
    serde_json::json!({ "sha": hash, "kind": "committed" })
}

/// A response that asks for these tool calls.
fn asking(request: &str, tool_calls: &[&str]) -> String {
    let blocks: Vec<String> = tool_calls
        .iter()
        .map(|id| format!(r#"{{"type":"tool_use","id":"{id}","name":"Bash"}}"#))
        .collect();
    response(request, None, &blocks.join(","))
}

fn write_records(records: &Path, lines: &[String]) {
    std::fs::write(records.join("s1.jsonl"), lines.join("\n") + "\n").unwrap();
}

fn tool_row(shelf: &Shelf, tool_call: &str) -> Value {
    let rows = shelf.ok(&["rows"]);
    let mut rows = rows
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    rows.find(|row| row["tool_call"] == tool_call).unwrap()
}

#[test]
fn the_row_of_a_tool_call_holds_the_commit_its_record_says_it_made() {
    let (shelf, records) = records_of("made");
    let lines = [asking("r1", &["t1", "t2"]), result("t1", commit("a1b2c3d"))];
    write_records(&records, &lines);
    let said = import(&shelf, &records);
    assert!(
        said.contains("commits that tool calls made: 1 new\n"),
        "{said}"
    );
    assert!(
        said.contains("commits that could not be used: 0\n"),
        "{said}"
    );
    let new = serde_json::json!([{ "commit": "a1b2c3d", "how": "new" }]);
    assert_eq!(tool_row(&shelf, "t1")["made"], new);
    let other = tool_row(&shelf, "t2");
    assert_eq!(other.get("made"), Some(&Value::Null));

    let kept = shelf.kept();
    for text in [shelf.bytes(), shelf.ok(&["rows"])] {
        assert!(!text.contains(BRANCH), "{text}");
    }
    let again = import(&shelf, &records);
    assert!(
        again.contains("commits that tool calls made: 0 new\n"),
        "{again}"
    );
    assert_eq!(shelf.kept(), kept);
}

#[test]
fn a_ledger_written_before_gets_the_commits_from_another_import() {
    let (shelf, records) = records_of("made_before");
    // The first line has the kinds of the first form, which holds no commit made.
    let both = both_old_lines();
    let before = both.lines().next().unwrap().to_string() + "\n";
    std::fs::write(&shelf.ledger, &before).unwrap();
    assert_eq!(tool_row(&shelf, "t1")["made"], Value::Null);

    let lines = [asking("r1", &["t1"]), result("t1", commit("a1b2c3d"))];
    write_records(&records, &lines);
    let said = import(&shelf, &records);
    assert!(said.starts_with("calls: 0 new"), "{said}");
    assert!(
        said.contains("commits that tool calls made: 1 new\n"),
        "{said}"
    );
    assert_eq!(std::fs::read_to_string(&shelf.ledger).unwrap(), before);
    assert_eq!(tool_row(&shelf, "t1")["made"][0]["commit"], "a1b2c3d");
    assert_eq!(shelf.rows().len(), 1);
}

/// A response received on this branch in this directory.
fn response_in(request: &str, branch: &str, directory: &str) -> String {
    let place = format!(r#""sessionId":"s1","gitBranch":"{branch}","cwd":"{directory}","#);
    response(request, None, "").replace(r#""sessionId":"s1","#, &place)
}

fn site_of(shelf: &Shelf, call: &str) -> [Value; 2] {
    let rows = shelf.ok(&["rows"]);
    let mut rows = rows
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let row = rows.find(|row| row["call"] == call).unwrap();
    ["branch", "worktree"].map(|name| row.get(name).cloned().unwrap())
}

#[test]
fn the_row_of_a_call_says_the_branch_and_the_worktree_and_no_path() {
    let (shelf, records) = records_of("site");
    let lines = [
        response_in("r1", "feat/login", "/srv/demo/.worktrees/login/src"),
        response_in("r2", "main", "/srv/demo"),
        response_in("r3", "HEAD", "/srv/demo"),
        // One response stands on two lines, which name two branches.
        response_in("r4", "one", "/srv/demo/.worktrees/login"),
        response_in("r4", "two", "/srv/demo/.worktrees/login"),
    ];
    // Imported once without them, as a tokenprobe of before did.
    let bare = ["r1", "r2", "r3", "r4"].map(|request| response(request, None, ""));
    write_records(&records, &bare);
    import(&shelf, &records);
    assert_eq!(site_of(&shelf, "r1"), [Value::Null, Value::Null]);

    write_records(&records, &lines);
    let said = import(&shelf, &records);
    assert!(said.starts_with("calls: 0 new"), "{said}");
    assert!(
        said.contains("places calls were made in: 4 new\n"),
        "{said}"
    );
    assert_eq!(site_of(&shelf, "r1"), ["feat/login", "login"]);
    assert_eq!(site_of(&shelf, "r2"), [Value::from("main"), Value::Null]);
    assert_eq!(site_of(&shelf, "r3"), [Value::Null, Value::Null]);
    assert_eq!(site_of(&shelf, "r4"), [Value::Null, Value::from("login")]);

    let (held, kept) = (shelf.bytes(), shelf.kept());
    assert!(!held.contains("srv") && !held.contains("src"), "{held}");
    import(&shelf, &records);
    assert_eq!(shelf.kept(), kept);
}

fn costs_of(shelf: &Shelf, call: &str) -> Value {
    let rows = shelf.rows();
    let row = rows.iter().find(|row| row["call"] == call).unwrap();
    row["costs"].clone()
}

#[test]
fn a_call_has_a_line_of_cost_for_each_ground_and_none_fills_another() {
    let (shelf, records) = records_of("costs");
    let of = |request: &str, model: &str, day: &str, input: &str| {
        response(request, None, "")
            .replace(r#""model":"x""#, &format!(r#""model":"{model}""#))
            .replace("2026-12-02", day)
            .replace(
                r#""input_tokens":1,"#,
                &format!(r#""input_tokens":{input},"#),
            )
            .replace(
                r#""cache_read_input_tokens":0"#,
                r#""cache_read_input_tokens":1000"#,
            )
    };
    let writing = |line: String| {
        line.replace(
            r#""cache_creation_input_tokens":0"#,
            r#""cache_creation_input_tokens":11000,"cache_creation":{"ephemeral_5m_input_tokens":1000,"ephemeral_1h_input_tokens":10000}"#,
        )
    };
    let lines = [
        // The cache reads of this model became cheaper on a day in between.
        of("before", "claude-sonnet-5-5", "2026-10-06", "0"),
        of("after", "claude-sonnet-5-5", "2026-10-07", "0"),
        // The prices of this one go by the length of the prompt, cache and all.
        of("short", "claude-haiku-5-5", "2026-12-02", "99000"),
        of("long", "claude-haiku-5-5", "2026-12-02", "99001"),
        of("dated", "claude-haiku-4-5-20251001", "2026-12-02", "0"),
        of("early", "claude-opus-5-6", "2026-12-20", "0"),
        of("other", "x", "2026-12-02", "0"),
        // What is written to the cache for an hour has another price than for five minutes.
        writing(of("written", "claude-sonnet-5-5", "2026-10-07", "0")),
        writing(of("ours", "x", "2026-12-02", "0")),
    ];
    write_records(&records, &lines);
    import(&shelf, &records);
    let listed = |call: &str| costs_of(&shelf, call)["list"].clone();
    let usd = |text: &str| serde_json::json!({ "usd": text });
    let absent = |why: &str| serde_json::json!({ "absent": why });
    assert_eq!(listed("before"), usd("0.00022"));
    assert_eq!(listed("after"), usd("0.00012"));
    assert_eq!(listed("written"), usd("0.04262"));
    assert_eq!(listed("short"), usd("0.009911"));
    assert_eq!(listed("long"), usd("0.0495555"));
    assert_eq!(listed("dated"), usd("0.00011"));
    assert_eq!(listed("early"), absent("no_price_at_that_time"));
    assert_eq!(listed("other"), absent("model_not_in_table"));
    assert_eq!(
        costs_of(&shelf, "after")["reported"],
        absent("not_reported")
    );

    let file = shelf.ledger.with_extension("prices.json");
    let table = |model: &str| {
        let prices = format!(
            r#"{{"basis":"an agreement","prices":[{{"model":"{model}","input":"1","output":"1","cache_read":"0","cache_write_five_minutes":"1","cache_write_one_hour":"2"}}]}}"#
        );
        std::fs::write(&file, prices).unwrap();
    };
    let set = |line: &'static str| ["prices", "set", line, file.to_str().unwrap()];
    table("x");
    shelf.ok(&set("ours"));
    let kept = shelf.kept();
    shelf.ok(&set("ours"));
    assert_eq!(shelf.kept(), kept);
    assert_eq!(
        costs_of(&shelf, "other"),
        serde_json::json!({
            "list": absent("model_not_in_table"),
            "ours": usd("0.000002"),
            "reported": absent("not_reported"),
        })
    );
    assert_eq!(costs_of(&shelf, "ours")["ours"], usd("0.021002"));
    assert_eq!(
        costs_of(&shelf, "after")["ours"],
        absent("model_not_in_table")
    );
    assert_eq!(listed("after"), usd("0.00012"));

    // The provided list, as it is shown, can be registered, but not in place of itself.
    std::fs::write(&file, shelf.ok(&["prices", "show", "list"])).unwrap();
    for line in ["list", "reported"] {
        let said = shelf.refused(&set(line));
        assert!(said.contains("is tokenprobe's own"), "{said}");
    }
    shelf.ok(&set("copy"));
    for call in [
        "before", "after", "short", "long", "dated", "early", "other",
    ] {
        let costs = costs_of(&shelf, call);
        assert_eq!(costs["copy"], costs["list"], "{call}");
    }
    let said = shelf.ok(&["prices", "list"]);
    let lines: Vec<&str> = said
        .lines()
        .filter_map(|line| line.split(':').next())
        .collect();
    assert_eq!(lines, ["copy", "list", "ours"]);
}

#[test]
fn a_branch_and_a_directory_of_another_type_are_counted_and_the_call_is_kept() {
    let (shelf, records) = records_of("site_wrong");
    let line = response("r1", None, "").replace(
        r#""sessionId":"s1","#,
        r#""sessionId":"s1","gitBranch":5,"cwd":["x"],"#,
    );
    write_records(&records, &[line]);
    let said = import(&shelf, &records);
    assert!(said.starts_with("calls: 1 new"), "{said}");
    assert!(
        said.contains("names of branches and worktrees that could not be used: 2\n"),
        "{said}"
    );
    assert_eq!(site_of(&shelf, "r1"), [Value::Null, Value::Null]);
}

/// What stands in the paths and commands of inputs and reaches neither the ledger nor a row.
const PLACE: &str = "place-name-5e1d";

#[test]
fn no_text_of_a_prompt_a_response_or_a_tool_is_kept_or_handed_on() {
    let (shelf, records) = records_of("content");
    let prompt = serde_json::json!({
        "type": "user", "uuid": "p", "parentUuid": null, "sessionId": "s1", "promptId": "p1",
        "message": { "content": PLACE },
    });
    let content = [
        serde_json::json!({ "type": "text", "text": PLACE }),
        serde_json::json!({ "type": "thinking", "thinking": PLACE }),
        serde_json::json!({ "type": "tool_use", "id": "t1", "name": "Bash", "input": {
            "command": format!("echo {PLACE}"), "description": PLACE, PLACE: PLACE,
        }}),
    ];
    let output = serde_json::json!({
        "type": "user", "uuid": "o", "parentUuid": "u-r1", "sessionId": "s1",
        "toolUseResult": { "stdout": PLACE, "stderr": PLACE, PLACE: PLACE },
        "message": { "content": [
            { "type": "tool_result", "tool_use_id": "t1", "content": PLACE },
        ] },
    });
    let content = content.map(|block| block.to_string()).join(",");
    let lines = [
        prompt.to_string(),
        response("r1", None, &content),
        output.to_string(),
    ];
    write_records(&records, &lines);
    let said = import(&shelf, &records);
    assert!(said.starts_with("calls: 1 new"), "{said}");
    assert_eq!(tool_calls(&shelf), ["t1"]);
    for (what, text) in [
        ("the ledger", shelf.bytes()),
        ("import", said),
        ("rows", shelf.ok(&["rows"])),
        ("spans", shelf.ok(&["spans"])),
        ("report", shelf.ok(&["report"])),
    ] {
        assert!(!text.contains(PLACE), "{what}: {text}");
    }
}

/// A response that asks for these tool calls, each with its input.
fn working(request: &str, tool_calls: &[(&str, Value)]) -> String {
    let blocks: Vec<String> = tool_calls
        .iter()
        .map(|(id, input)| {
            serde_json::json!({ "type": "tool_use", "id": id, "name": "Bash", "input": input })
                .to_string()
        })
        .collect();
    response(request, None, &blocks.join(","))
}

fn call_row(shelf: &Shelf, call: &str) -> Value {
    let rows = shelf.rows();
    rows.into_iter().find(|row| row["call"] == call).unwrap()
}

#[test]
fn the_rows_say_what_a_call_served_and_hold_no_path_and_no_command() {
    let (shelf, records) = records_of("work");
    let file = format!("/srv/{PLACE}/.worktrees/login/{PLACE}.rs");
    let command = format!("cd /srv/{PLACE}/.worktrees/search && grep {PLACE} a");
    let docs = format!("/srv/{PLACE}/.worktrees/docs");
    let prompted = |line: String| line.replace(r#""parentUuid":null"#, r#""parentUuid":"p""#);
    let asked = serde_json::json!({
        "type": "user", "uuid": "p", "parentUuid": null, "sessionId": "s1", "promptId": "p1",
        "message": { "content": PLACE },
    });
    let lines = [
        working(
            "r1",
            &[
                ("t1", serde_json::json!({ "file_path": file })),
                ("t2", serde_json::json!({ "command": command })),
            ],
        ),
        result("t1", commit("a1b2c3d")),
        response_in("r2", "main", "/srv/demo/.worktrees/notes"),
        response_in("r3", "feat/login", "/srv/demo"),
        response_in("r4", "main", "/srv/demo"),
        asked.to_string(),
        prompted(response("r5", None, "")),
        prompted(working(
            "r6",
            &[("t6", serde_json::json!({ "path": docs }))],
        )),
    ];
    write_records(&records, &lines);
    let said = import(&shelf, &records);
    assert!(
        said.contains("places that tool calls worked on: 3 new\n"),
        "{said}"
    );

    let one = |name: &str, of: &str, rests_on: &str| {
        let mut work = serde_json::json!({ "rests_on": rests_on, "strength": "estimate" });
        work[of] = Value::from(name);
        work
    };
    let several = serde_json::json!({
        "several": [{ "worktree": "login" }, { "worktree": "search" }],
        "rests_on": "worked_on",
    });
    let mut of_prompt = one("docs", "worktree", "prompt");
    of_prompt["prompt"] = Value::from("p1");
    for (call, work) in [
        ("r1", several),
        ("r2", one("notes", "worktree", "made_in")),
        ("r3", one("feat/login", "branch", "branch")),
        ("r4", Value::Null),
        ("r5", of_prompt),
        ("r6", one("docs", "worktree", "worked_on")),
    ] {
        assert_eq!(call_row(&shelf, call).get("work"), Some(&work), "{call}");
    }
    assert!(has_tag(&call_row(&shelf, "r3"), "#branch:feat/login"));
    assert_eq!(call_row(&shelf, "r1")["tags"], serde_json::json!([]));
    assert_eq!(call_row(&shelf, "r4")["tags"], serde_json::json!([]));

    let commit_row = tool_row(&shelf, "t1");
    assert_eq!(commit_row["made"][0]["commit"], "a1b2c3d");
    let work = one("login", "worktree", "worked_on");
    assert_eq!(commit_row["work"], work);
    let from = serde_json::json!([
        { "work": work, "by": "tokenprobe", "at": null, "strength": "estimate" }
    ]);
    let tags = serde_json::json!([{ "tag": "#worktree:login", "from": from }]);
    assert_eq!(commit_row["tags"], tags);
    assert!(has_tag(&tool_row(&shelf, "t2"), "#worktree:search"));

    let spans = shelf.ok(&["spans"]);
    let kept = shelf.kept();
    for text in [shelf.bytes(), shelf.ok(&["rows"]), spans] {
        assert!(!text.contains(PLACE), "{text}");
    }
    let again = import(&shelf, &records);
    assert!(
        again.contains("places that tool calls worked on: 0 new\n"),
        "{again}"
    );
    assert_eq!(shelf.kept(), kept);
}

#[test]
fn the_row_of_a_call_says_its_skill_what_started_its_run_and_the_repository_it_was_made_in() {
    let (shelf, records) = records_of("skill");
    let user = |uuid: &str, parent: &str, tool_call: &str| {
        serde_json::json!({
            "type": "user", "uuid": uuid, "parentUuid": parent, "sessionId": "s1",
            "promptId": "p1",
            "message": { "content": [
                { "type": "tool_result", "tool_use_id": tool_call, "content": BRANCH },
            ] },
        })
        .to_string()
    };
    let placed = |line: String, uuid: &str, parent: &str, skill: &str| {
        let mut line: Value = serde_json::from_str(&line).unwrap();
        line["uuid"] = Value::from(uuid);
        line["parentUuid"] = Value::from(parent);
        line["attributionSkill"] = Value::from(skill);
        line["cwd"] = Value::from(format!("/srv/{PLACE}/here/src"));
        line.to_string()
    };
    let load = r#"{"type":"tool_use","id":"t1","name":"Skill","input":{"skill":"draft"}}"#;
    let start = r#"{"type":"tool_use","id":"t2","name":"Agent"}"#;
    let bare = [response("r1", None, load), response("r2", None, start)];
    write_records(&records, &bare);
    import(&shelf, &records);
    let row = call_row(&shelf, "r2");
    assert_eq!(
        (row.get("skill"), row.get("repo")),
        (Some(&Value::Null), Some(&Value::Null))
    );

    let lines = [
        user("u0", "none", "t0"),
        response("r1", None, load).replace(r#""parentUuid":null"#, r#""parentUuid":"u0""#),
        user("u1", "u-r1", "t1"),
        placed(response("r2", None, start), "a2", "u1", "draft"),
        // One response on two lines that name two skills.
        placed(response("r3", None, ""), "a3", "a2", "draft"),
        placed(response("r3", None, ""), "a4", "a3", "review"),
    ];
    write_records(&records, &lines);
    let below = records.join("s1/subagents");
    std::fs::create_dir_all(&below).unwrap();
    let of_agent = response("r4", Some("a1"), &used_of("t3"));
    std::fs::write(
        below.join("agent-a1.jsonl"),
        placed(of_agent, "b1", "b0", "draft") + "\n",
    )
    .unwrap();
    let meta = r#"{"agentType":"helper","toolUseId":"t2"}"#;
    std::fs::write(below.join("agent-a1.meta.json"), meta).unwrap();
    let here = format!("/srv/{PLACE}/here");
    let repos = repos_of(&records, &[("acme/here", &here)]);
    let again = || shelf.ok(&["import", records.to_str().unwrap(), "--repos", &repos]);
    let said = again();
    assert!(
        said.contains("skills calls were made in: 4 new\n"),
        "{said}"
    );
    assert!(
        said.contains("names of skills that could not be used: 0\n"),
        "{said}"
    );

    let row = call_row(&shelf, "r2");
    let draft = |loaded_by: Value| serde_json::json!({ "name": "draft", "loaded_by": loaded_by });
    assert_eq!(row["skill"], draft("t1".into()));
    assert_eq!(
        (&row["run"], &row["repo"]),
        (&"main".into(), &"acme/here".into())
    );
    assert_eq!(call_row(&shelf, "r1")["skill"], Value::Null);
    assert_eq!(call_row(&shelf, "r3")["skill"], Value::Null);
    let run = serde_json::json!({ "agent": "a1", "name": "helper", "started_by": "t2" });
    let row = call_row(&shelf, "r4");
    assert_eq!((&row["skill"], &row["run"]), (&draft(Value::Null), &run));
    assert_eq!(tool_row(&shelf, "t3")["run"], run);
    assert_eq!(tool_row(&shelf, "t2")["asked_by"], "r2");

    let kept = shelf.kept();
    let held = shelf.bytes();
    assert!(!held.contains(PLACE) && !held.contains(BRANCH), "{held}");
    again();
    assert_eq!(shelf.kept(), kept);
}

#[test]
fn a_name_of_a_skill_that_cannot_be_used_is_counted_and_the_call_is_kept() {
    let (shelf, records) = records_of("skill_refused");
    let named = |request: &str, skill: Value| {
        let mut line: Value = serde_json::from_str(&response(request, None, "")).unwrap();
        line["attributionSkill"] = skill;
        line.to_string()
    };
    let lines = [named("r1", 7.into()), named("r2", "a".repeat(257).into())];
    write_records(&records, &lines);
    let said = import(&shelf, &records);
    assert!(said.starts_with("calls: 2 new"), "{said}");
    assert!(
        said.contains("names of skills that could not be used: 2\n"),
        "{said}"
    );
}

/// The block that asks for a tool call.
fn used_of(tool_call: &str) -> String {
    format!(r#"{{"type":"tool_use","id":"{tool_call}","name":"Bash"}}"#)
}

/// Which directory is which repository, in a file beside the records.
fn repos_of(records: &Path, all: &[(&str, &str)]) -> String {
    let all: Vec<Value> = all
        .iter()
        .map(|(repo, path)| serde_json::json!({ "repo": repo, "path": path, "other": true }))
        .collect();
    let file = records.with_file_name("repos.json");
    std::fs::write(&file, Value::from(all).to_string()).unwrap();
    file.to_str().unwrap().to_string()
}

#[test]
fn the_rows_say_the_repository_of_the_work_by_the_name_the_user_gave_and_hold_no_path() {
    let (shelf, records) = records_of("work_repo");
    let here = format!("/srv/{PLACE}/here");
    let far = format!("/srv/{PLACE}/far");
    let in_here = |line: String| {
        let place = format!(r#""sessionId":"s1","gitBranch":"main","cwd":"{here}","#);
        line.replace(r#""sessionId":"s1","#, &place)
    };
    let path = |path: String| serde_json::json!({ "file_path": path });
    let lines = [
        in_here(working(
            "r1",
            &[("t1", path(format!("{far}/.worktrees/login/a.rs")))],
        )),
        in_here(working("r2", &[("t2", path(format!("{far}/a.rs")))])),
        in_here(response("r3", None, "")),
        in_here(working(
            "r4",
            &[(
                "t4",
                serde_json::json!({ "command": format!("cat {far}/a {here}/b") }),
            )],
        )),
        response_in("r5", "main", "/srv/elsewhere"),
    ];
    write_records(&records, &lines);
    import(&shelf, &records);
    let login = serde_json::json!(
        { "worktree": "login", "rests_on": "worked_on", "strength": "estimate" }
    );
    assert_eq!(call_row(&shelf, "r1")["work"], login);
    assert_eq!(call_row(&shelf, "r3")["work"], Value::Null);

    // Named later, it reaches the calls that are held.
    let repos = repos_of(&records, &[("acme/here", &here), ("acme/far", &far)]);
    let again = || shelf.ok(&["import", records.to_str().unwrap(), "--repos", &repos]);
    let said = again();
    assert!(said.starts_with("calls: 0 new"), "{said}");
    let alone = |repo: &str, rests_on: &str| serde_json::json!({ "repo": repo, "rests_on": rests_on, "strength": "estimate" });
    let mut of_far = login;
    of_far["repo"] = Value::from("acme/far");
    let several = serde_json::json!({
        "several": [{ "repo": "acme/far" }, { "repo": "acme/here" }],
        "rests_on": "worked_on",
    });
    for (call, work, tags) in [
        ("r1", of_far, vec!["#repo:acme/far", "#worktree:login"]),
        ("r2", alone("acme/far", "worked_on"), vec!["#repo:acme/far"]),
        ("r3", alone("acme/here", "made_in"), vec!["#repo:acme/here"]),
        ("r4", several, vec![]),
        ("r5", Value::Null, vec![]),
    ] {
        let row = call_row(&shelf, call);
        assert_eq!(row["work"], work, "{call}");
        let given: Vec<&str> = row["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tag| text(&tag["tag"]))
            .collect();
        assert_eq!(given, tags, "{call}");
    }

    let kept = shelf.kept();
    for output in [
        shelf.bytes(),
        shelf.ok(&["rows"]),
        shelf.ok(&["spans"]),
        said,
    ] {
        assert!(!output.contains(PLACE), "{output}");
    }
    again();
    assert_eq!(shelf.kept(), kept);
}

#[test]
fn a_file_of_repositories_that_cannot_be_used_stops_the_import() {
    let (shelf, records) = records_of("work_repo_refused");
    write_records(&records, &[asking("r1", &["t1"])]);
    let repos = repos_of(&records, &[("acme/demo", "demo")]);
    let said = shelf.refused(&["import", records.to_str().unwrap(), "--repos", &repos]);
    assert!(
        said.contains("the path of acme/demo is not absolute"),
        "{said}"
    );
    assert!(!common::store(&shelf.ledger).path().exists());
}

#[test]
fn a_ledger_written_before_gets_what_was_worked_on_from_another_import() {
    for version in 1..=6 {
        let (shelf, records) = records_of(&format!("worked_before_{version}"));
        // A line with no such fact has the shape of every version before.
        let of_before = format!(r#"{{"v":{version},"#);
        let both = both_old_lines().replace(r#"{"v":1,"#, &of_before);
        let before = both.lines().next().unwrap().to_string() + "\n";
        std::fs::write(&shelf.ledger, &before).unwrap();
        assert_eq!(call_row(&shelf, "r1")["work"], Value::Null);

        let input = serde_json::json!({ "path": "/srv/demo/.worktrees/login" });
        write_records(&records, &[working("r1", &[("t1", input)])]);
        let said = import(&shelf, &records);
        assert!(said.starts_with("calls: 0 new"), "{said}");
        assert!(
            said.contains("places that tool calls worked on: 1 new\n"),
            "{said}"
        );
        assert_eq!(std::fs::read_to_string(&shelf.ledger).unwrap(), before);
        assert_eq!(call_row(&shelf, "r1")["work"]["worktree"], "login");
    }
}

#[test]
fn a_tool_call_whose_call_is_not_known_has_its_commit_on_a_row_that_takes_labels() {
    let (shelf, records) = records_of("made_alone");
    // No response asked for `t9`, and two calls are said to have asked for `t2`.
    let lines = [
        asking("r1", &["t2"]),
        asking("r2", &["t2"]),
        result("t2", commit("a1b2c3d")),
        result("t9", commit("b2c3d4e")),
    ];
    write_records(&records, &lines);
    import(&shelf, &records);
    for (tool_call, hash) in [("t2", "a1b2c3d"), ("t9", "b2c3d4e")] {
        let row = tool_row(&shelf, tool_call);
        assert_eq!(row["asked_by"], Value::Null, "{row}");
        assert_eq!(row["made"][0]["commit"], hash, "{row}");
    }
    assert_eq!(shelf.rows().len(), 2);

    shelf.ok(&["label", "--by", "me", "--tool-call", "t9", "--tag", "#mine"]);
    assert!(has_tag(&tool_row(&shelf, "t9"), "#mine"));
}

/// The commit is told by one file, and the response that asked for the tool call by a later one.
#[test]
fn a_commit_is_counted_once_and_goes_to_the_call_that_is_told_later() {
    let (shelf, records) = records_of("made_before_its_call");
    write_records(&records, &[result("t1", commit("a1b2c3d"))]);
    for (new, unusable) in [(1, 0), (0, 0)] {
        let said = import(&shelf, &records);
        for line in [
            format!("commits that tool calls made: {new} new\n"),
            format!("commits that could not be used: {unusable}\n"),
        ] {
            assert!(said.contains(&line), "{line}: {said}");
        }
    }
    assert_eq!(tool_row(&shelf, "t1")["asked_by"], Value::Null);
    // The file tells of both now: the commit was held already.
    let lines = [asking("r1", &["t1"]), result("t1", commit("a1b2c3d"))];
    write_records(&records, &lines);
    let said = import(&shelf, &records);
    assert!(
        said.contains("commits that tool calls made: 0 new\n"),
        "{said}"
    );
    let row = tool_row(&shelf, "t1");
    assert_eq!(row["asked_by"], "r1");
    assert_eq!(row["made"].as_array().map(Vec::len), Some(1));
    assert_eq!(tool_calls(&shelf), ["t1"]);
}

/// A commit of an older ledger whose tool call no response is said to have asked for.
#[test]
fn a_commit_of_an_older_ledger_with_no_call_has_a_row() {
    let (shelf, _) = records_of("made_alone_before");
    let made = serde_json::json!({ "made": { "tool_call": "t9", "commit": "a1b2c3d" } });
    std::fs::write(&shelf.ledger, common::old_lines(&[vec![made]])).unwrap();
    let row = tool_row(&shelf, "t9");
    assert_eq!(row["asked_by"], Value::Null, "{row}");
    assert_eq!(row["made"][0]["commit"], "a1b2c3d", "{row}");
    shelf.ok(&["label", "--by", "me", "--tool-call", "t9", "--tag", "#mine"]);
    assert!(has_tag(&tool_row(&shelf, "t9"), "#mine"));
}

#[test]
fn how_a_commit_came_about_is_added_by_a_later_record_and_is_no_new_commit() {
    let (shelf, records) = records_of("made_how");
    let untold = result("t1", serde_json::json!({ "sha": "a1b2c3d" }));
    write_records(&records, &[asking("r1", &["t1"]), untold.clone()]);
    let said = import(&shelf, &records);
    assert!(
        said.contains("commits that tool calls made: 1 new\n"),
        "{said}"
    );
    assert_eq!(tool_row(&shelf, "t1")["made"][0]["how"], Value::Null);

    let told = result("t1", commit("a1b2c3d"));
    write_records(&records, &[asking("r1", &["t1"]), untold, told]);
    let said = import(&shelf, &records);
    assert!(
        said.contains("commits that tool calls made: 0 new\n"),
        "{said}"
    );
    let made = serde_json::json!([{ "commit": "a1b2c3d", "how": "new" }]);
    assert_eq!(tool_row(&shelf, "t1")["made"], made);
}

#[test]
fn each_way_a_commit_came_about_reaches_its_row_and_what_is_no_hash_is_counted() {
    let (shelf, records) = records_of("made_ways");
    let way = |hash: &str, kind: &str| serde_json::json!({ "sha": hash, "kind": kind });
    let lines = [
        asking("r1", &["t1", "t2", "t3"]),
        result("t1", way("a1b2c3d", "amended")),
        result("t2", way("b2c3d4e", "cherry-picked")),
        result("t3", commit("not a hash")),
    ];
    write_records(&records, &lines);
    let said = import(&shelf, &records);
    assert!(
        said.contains("commits that tool calls made: 2 new\n"),
        "{said}"
    );
    assert!(
        said.contains("commits that could not be used: 1\n"),
        "{said}"
    );
    for (tool_call, hash, how) in [
        ("t1", "a1b2c3d", "amended"),
        ("t2", "b2c3d4e", "cherry_picked"),
    ] {
        let made = serde_json::json!([{ "commit": hash, "how": how }]);
        assert_eq!(tool_row(&shelf, tool_call)["made"], made);
    }
    assert_eq!(tool_row(&shelf, "t3")["made"], Value::Null);
}

#[test]
fn a_name_or_an_addressee_that_cannot_be_used_keeps_the_call() {
    let (shelf, records) = records_of("unused_values");
    let message = r#"{"type":"tool_use","id":"t1","name":"SendMessage","input":{"to":7}}"#;
    let line = response("r1", None, message) + "\n";
    std::fs::write(records.join("s1.jsonl"), line).unwrap();
    let subagents = records.join("s1").join("subagents");
    std::fs::create_dir_all(&subagents).unwrap();
    std::fs::write(subagents.join("agent-a1.meta.json"), r#"{"agentType":7}"#).unwrap();
    let line = response("r2", Some("a1"), "") + "\n";
    std::fs::write(subagents.join("agent-a1.jsonl"), line).unwrap();
    // A name that is text and no word of the core.
    std::fs::write(
        subagents.join("agent-a2.meta.json"),
        r#"{"agentType":"a\nb"}"#,
    )
    .unwrap();
    let line = response("r3", Some("a2"), "") + "\n";
    std::fs::write(subagents.join("agent-a2.jsonl"), line).unwrap();
    let said = import(&shelf, &records);
    assert!(
        said.contains("subagent names that could not be used: 2\n"),
        "{said}"
    );
    assert!(
        said.contains("message addressees that could not be used: 1\n"),
        "{said}"
    );
    assert_eq!(output_of(&shelf.rows()), 6);
}

#[test]
fn a_call_whose_way_to_a_prompt_cannot_be_used_keeps_its_tokens() {
    let line = |request: &str, agent: Option<&str>| {
        response(request, agent, "").replace(r#""parentUuid":null"#, r#""parentUuid":7"#)
    };
    let (main, main_records) = records_of("way_of_the_session");
    std::fs::write(main_records.join("s1.jsonl"), line("r1", None) + "\n").unwrap();
    let (sub, sub_records) = records_of("way_of_a_subagent");
    let subagents = sub_records.join("s1").join("subagents");
    std::fs::create_dir_all(&subagents).unwrap();
    std::fs::write(subagents.join("agent-a1.meta.json"), "{}").unwrap();
    std::fs::write(
        subagents.join("agent-a1.jsonl"),
        line("r2", Some("a1")) + "\n",
    )
    .unwrap();
    // An id that is only space.
    let (blank, blank_records) = records_of("way_to_a_blank");
    let line = response("r3", None, "").replace(r#""type":"#, r#""promptId":" ","type":"#);
    std::fs::write(blank_records.join("s1.jsonl"), line + "\n").unwrap();
    for (shelf, records) in [
        (main, main_records),
        (sub, sub_records),
        (blank, blank_records),
    ] {
        let said = import(&shelf, &records);
        assert!(
            said.contains("calls whose way to a prompt could not be used: 1\n"),
            "{said}"
        );
        let report = shelf.ok(&["report"]);
        assert!(
            report.contains("inputs that could not be read: 0\n"),
            "{report}"
        );
        assert_eq!(output_of(&shelf.rows()), 2);
    }
}

/// ADR-161: only the ids a way goes by are refused when they are blank. The others cost no call.
#[test]
fn a_blank_id_beside_the_way_costs_no_call() {
    let (shelf, records) = records_of("blank_beside");
    let block = r#"{"type":"tool_use","id":" ","name":"Agent","input":{}}"#;
    std::fs::write(records.join("s1.jsonl"), response("r1", None, block) + "\n").unwrap();
    let subagents = records.join("s1").join("subagents");
    std::fs::create_dir_all(&subagents).unwrap();
    std::fs::write(
        subagents.join("agent-a1.meta.json"),
        r#"{"toolUseId":" ","parentAgentId":" "}"#,
    )
    .unwrap();
    std::fs::write(
        subagents.join("agent-a1.jsonl"),
        response("r2", Some("a1"), "") + "\n",
    )
    .unwrap();
    let said = import(&shelf, &records);
    assert!(said.starts_with("calls: 2 new"), "{said}");
    assert!(
        said.contains("records that could not be read: 0\n"),
        "{said}"
    );
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_named_and_the_rest_is_imported() {
    use std::os::unix::fs::PermissionsExt;

    let (shelf, records) = records_of("unopened");
    std::fs::write(records.join("a.jsonl"), response("r1", None, "") + "\n").unwrap();
    let closed = records.join("b.jsonl");
    std::fs::write(&closed, response("r2", None, "") + "\n").unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    // A user that reads every file, as root does, cannot make one.
    if std::fs::read(&closed).is_ok() {
        return;
    }
    let out = shelf.run(&["import", records.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(
        said.contains("files and directories not read: 1\n"),
        "{said}"
    );
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(why.contains("b.jsonl was not read: "), "{why}");
    assert_eq!(shelf.rows().len(), 1);
    // The path given itself stops the import, and says why.
    let why = shelf.refused(&["import", closed.to_str().unwrap()]);
    assert!(why.contains("b.jsonl): "), "{why}");
}

#[test]
fn a_tag_is_not_given_and_taken_back_at_once() {
    let shelf = Shelf::of("both", "two_prompts");
    let kept = shelf.kept();
    let call = text(&shelf.rows()[0]["call"]).to_string();
    let said = shelf.refused(&[
        "label", "--by", "me", "--call", &call, "--tag", "a", "--no-tag", "a",
    ]);
    assert!(said.contains("nothing was kept"), "{said}");
    let said = shelf.refused(&["label", "--by", "me", "--call", "", "--tag", "a"]);
    assert!(said.contains("--call: it is empty"), "{said}");
    assert_eq!(shelf.kept(), kept);
}

/// The row of this call.
fn row_of(shelf: &Shelf, call: &str) -> Value {
    let rows = shelf.rows();
    rows.into_iter().find(|row| row["call"] == call).unwrap()
}

#[test]
fn the_provided_chart_is_used_until_a_copy_of_it_is_and_the_labels_go_along() {
    let shelf = Shelf::of("provided", "two_prompts");
    let call = text(&shelf.rows()[0]["call"]).to_string();
    let label = |account: &str| {
        shelf.ok(&["label", "--by", "me", "--call", &call, "--account", account]);
    };
    label("fix");
    let row = row_of(&shelf, &call);
    assert_eq!(row["account"]["path"], serde_json::json!(["work", "fix"]));
    assert!(has_tag(&row, "#direct"));
    let said = shelf.refused(&["chart", "rename", "fix", "repair"]);
    assert!(
        said.contains("copy it, and change the copy; nothing was kept"),
        "{said}"
    );

    // The copy has accounts of its own, and the label is read as the copy of the one it names.
    shelf.ok(&["chart", "copy", "mine"]);
    shelf.ok(&["chart", "rename", "fix", "repair"]);
    let copied = row_of(&shelf, &call);
    assert_eq!(
        copied["account"]["path"],
        serde_json::json!(["work", "repair"])
    );
    assert_ne!(copied["account"]["id"], row["account"]["id"]);
    assert_eq!(copied["account"]["given_as"], row["account"]["given_as"]);

    // A row has the tags its account had when it was given.
    shelf.ok(&["chart", "tags", "repair", "#paid"]);
    let before = row_of(&shelf, &call);
    assert!(has_tag(&before, "#direct") && !has_tag(&before, "#paid"));
    label("repair");
    let after = row_of(&shelf, &call);
    assert!(!has_tag(&after, "#direct") && has_tag(&after, "#paid"));

    // The provided chart has no account for one of the copy, and the row says so.
    shelf.ok(&["chart", "use", "conventional"]);
    let away = row_of(&shelf, &call);
    assert_eq!(away["account"]["unlabelled"], "other_chart");
    shelf.ok(&["chart", "use", "mine"]);
    assert_eq!(row_of(&shelf, &call), after);
}

#[test]
fn a_chart_is_carried_to_another_ledger_with_its_ids_and_is_not_changed_there() {
    let from = Shelf::of("carried_from", "two_prompts");
    from.ok(&["chart", "copy", "ours"]);
    from.ok(&[
        "chart",
        "add",
        "review",
        "--under",
        "work",
        "--description",
        "Reading a change",
    ]);
    let to = Shelf::of("carried_to", "two_prompts");
    let file = to.ledger.with_extension("chart.json");
    let carry = || {
        std::fs::write(&file, from.ok(&["chart", "export"])).unwrap();
        to.ok(&["chart", "import", file.to_str().unwrap()]);
    };
    carry();
    let kept = to.kept();
    carry();
    assert_eq!(to.kept(), kept, "the same again adds nothing");
    assert!(
        !to.ok(&["chart", "list"]).contains("review"),
        "it is not used yet"
    );
    to.ok(&["chart", "use", "ours"]);
    assert_eq!(to.ok(&["chart", "list"]), from.ok(&["chart", "list"]));
    assert!(
        to.ok(&["chart", "list"])
            .contains("work > review  Reading a change")
    );
    assert!(
        to.refused(&["chart", "retire", "review"])
            .contains("was not made here, so it is not changed here")
    );

    // What its owner changes comes with the next file.
    from.ok(&["chart", "rename", "review", "reading"]);
    carry();
    assert!(to.ok(&["chart", "list"]).contains("work > reading"));
    assert!(
        to.ok(&["chart", "all"])
            .contains("of another ledger  (in use)")
    );
}

#[test]
fn a_chart_has_another_name_and_keeps_its_id_where_it_was_taken_in_too() {
    let (here, there) = (
        Shelf::of("name_here", "two_prompts"),
        Shelf::of("name_there", "two_prompts"),
    );
    let said = here.refused(&["chart", "name", "own"]);
    assert!(said.contains("copy it, and change the copy"), "{said}");
    here.ok(&["chart", "copy", "mine"]);
    let carry = || {
        let file = here.ledger.with_extension("chart.json");
        std::fs::write(&file, here.ok(&["chart", "export"])).unwrap();
        there.ok(&["chart", "import", file.to_str().unwrap()]);
    };
    carry();
    there.ok(&["chart", "use", "mine"]);
    let id = |shelf: &Shelf, name: &str| {
        let all = shelf.ok(&["chart", "all"]);
        let line = all.lines().find(|line| line.starts_with(name)).unwrap();
        assert!(line.ends_with("(in use)"), "{line}");
        line.split_whitespace().nth(1).unwrap().to_string()
    };
    let before = id(&here, "mine ");

    here.ok(&["chart", "name", "ours"]);
    let once = here.kept();
    here.ok(&["chart", "name", "ours"]);
    assert_eq!(here.kept(), once);
    assert_eq!(id(&here, "ours "), before);
    carry();
    assert_eq!(id(&there, "ours "), before);
    there.refused(&["chart", "name", "theirs"]);
}

#[test]
fn a_span_has_the_cache_in_its_input_and_the_labels_of_the_call() {
    let shelf = Shelf::of("spans", "two_prompts");
    let rows = shelf.rows();
    let call = text(&rows[0]["call"]);
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--call",
        call,
        "--account",
        "fix",
        "--tag",
        "#a",
    ]);
    let lines = shelf.ok(&["spans"]);
    assert_eq!(
        lines,
        shelf.ok(&["spans"]),
        "the same ledger gives the same lines"
    );
    let spans: Vec<Value> = lines
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .map(|line| line["resourceSpans"][0]["scopeSpans"][0]["spans"][0].clone())
        .collect();
    assert_eq!(spans.len(), rows.len());
    let value = |span: &Value, key: &str| -> Option<Value> {
        let attributes = span["attributes"].as_array().unwrap();
        let found = attributes
            .iter()
            .find(|attribute| attribute["key"] == key)?;
        found["value"].as_object().unwrap().values().next().cloned()
    };
    for (span, row) in spans.iter().zip(&rows) {
        assert_eq!(value(span, "tokenprobe.call.id").unwrap(), row["call"]);
        assert_eq!(value(span, "gen_ai.provider.name").unwrap(), "anthropic");
        let of = |kind: &str| row["tokens"][kind].as_u64().unwrap();
        let input = (of("input") + of("cache_read") + of("cache_write")).to_string();
        assert_eq!(value(span, "gen_ai.usage.input_tokens").unwrap(), *input);
        // What was not observed is not written, but why it is not.
        assert_eq!(value(span, "tokenprobe.cost.reported"), None);
        assert_eq!(value(span, "tokenprobe.cost.absent").unwrap(), "no_event");
        assert_eq!(
            (text(&span["traceId"]).len(), text(&span["spanId"]).len()),
            (32, 16)
        );
    }
    let labelled = value(&spans[0], "tokenprobe.account.path").unwrap();
    assert_eq!(labelled["values"][1]["stringValue"], "fix");
    let unlabelled = value(&spans[1], "tokenprobe.account.absent").unwrap();
    assert_eq!(unlabelled, rows[1]["account"]["unlabelled"]);
    let tags = value(&spans[0], "tokenprobe.tags").unwrap();
    assert_eq!(tags["values"][0]["stringValue"], "#a");
    let from = |list: &str| -> Vec<String> {
        let found = value(&spans[0], &format!("tokenprobe.tags.from.{list}")).unwrap();
        let values = found["values"].as_array().unwrap();
        values
            .iter()
            .map(|value| text(&value["stringValue"]).to_string())
            .collect()
    };
    let times = from("at");
    assert!(!times.is_empty() && times.iter().all(|at| at.ends_with('Z')));
    for list in ["tag", "by", "strength", "source"] {
        assert_eq!(from(list).len(), times.len(), "{list}");
    }
    // A tag rests on the same in the spans as in the rows.
    let labelled = shelf.rows();
    let in_rows = labelled[0]["tags"].as_array().unwrap().iter();
    let in_rows: Vec<Value> = in_rows
        .flat_map(|tag| tag["from"].as_array().unwrap().clone())
        .collect();
    let in_spans = from("source");
    let in_spans: Vec<Value> = in_spans
        .iter()
        .map(|source| serde_json::from_str(source).unwrap())
        .collect();
    assert_eq!(in_spans, in_rows);
    for member in ["by", "at", "strength"] {
        let each: Vec<&str> = in_spans.iter().map(|from| text(&from[member])).collect();
        assert_eq!(from(member), each, "{member}");
    }
    // The tag the account has rests on what gave the account.
    let account = &labelled[0]["account"]["from"];
    let of_account: Vec<&Value> = in_rows
        .iter()
        .filter(|from| from["of"] != Value::Null)
        .collect();
    assert_eq!(of_account.len(), 1);
    assert_eq!(&of_account[0]["of"], account);
    assert!(account["label"].is_string());
    for member in ["by", "at", "strength"] {
        assert_eq!(of_account[0][member], account[member], "{member}");
    }
}

/// The fields each row has, and those the first line says are left out.
fn members(rows: &str) -> (Vec<BTreeSet<String>>, Value) {
    let lines: Vec<Value> = rows
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let of = |line: &Value| line.as_object().unwrap().keys().cloned().collect();
    let (first, rest) = lines.split_first().unwrap();
    let rows = rest.iter().filter(|line| line["row"].is_string());
    (
        rows.map(of).collect(),
        first["tokenprobe_rows"]["left_out"].clone(),
    )
}

#[test]
fn each_destination_is_handed_the_fields_the_settings_say() {
    let shelf = Shelf::of("fields", "two_prompts");
    let (whole, spans) = (shelf.ok(&["rows"]), shelf.ok(&["spans"]));
    assert_eq!(members(&whole).1, Value::Null);
    assert!(!spans.contains("left_out"));

    // Settings that limit nothing change nothing, and neither does one for another destination.
    shelf.set("[export.dashboard]\nallow = [\"call\", \"at\", \"cost*\"]\n");
    assert_eq!(shelf.ok(&["rows"]), whole);
    assert_eq!(shelf.ok(&["spans"]), spans);
    let (rows, left_out) = members(&shelf.ok(&["rows", "--for", "dashboard"]));
    let of_a_call = ["at", "call", "costs", "row"].map(str::to_string);
    assert!(rows.contains(&BTreeSet::from(of_a_call)));
    assert!(left_out.as_array().unwrap().contains(&json!("session")));
    let limited = shelf.ok(&["spans", "--for", "dashboard"]);
    assert!(limited.contains("tokenprobe.left_out"));
    assert!(!limited.contains("gen_ai.conversation.id"));

    shelf.set("[export.default]\ndeny = [\"session\"]\n");
    let (rows, left_out) = members(&shelf.ok(&["rows"]));
    assert!(!rows.is_empty() && rows.iter().all(|row| !row.contains("session")));
    assert_eq!(left_out, json!(["session"]));
    assert!(!shelf.ok(&["spans"]).contains("gen_ai.conversation.id"));
}

#[test]
fn what_would_be_handed_over_is_shown_before_it_is() {
    let shelf = Shelf::empty("fields_shown");
    let of = |shown: &str, field: &str| -> String {
        let mut lines = shown.lines().map(|line| line.split_whitespace());
        let mut line = lines
            .find(|line| line.clone().nth(1) == Some(field))
            .unwrap();
        line.next().unwrap().to_string()
    };
    let shown = shelf.ok(&["fields"]);
    assert_eq!([of(&shown, "branch"), of(&shown, "at")], ["yes", "yes"]);
    shelf.set("[export.other]\ndeny = [\"branch\"]\n");
    assert!(shown.contains("[export."), "{shown}");
    let shown = shelf.ok(&["fields", "--for", "other"]);
    assert_eq!([of(&shown, "branch"), of(&shown, "at")], ["no", "yes"]);
}

/// Going on would hand over what the user meant to keep.
#[test]
fn settings_that_cannot_be_followed_stop_the_command_before_it_writes() {
    let shelf = Shelf::of("fields_refused", "two_prompts");
    let refused = |args: &[&str], why: &str| {
        let out = shelf.run(args);
        assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(said.contains(why), "{args:?}: {said}");
    };
    refused(&["rows", "--for", "dashboard"], "[export.dashboard]");
    shelf.set("[export.default]\ndeny = [\"worktre\"]\n");
    for command in ["rows", "spans", "fields"] {
        refused(&[command], "`worktre` is no field");
        refused(&[command, "--for", "defalt"], "[export.defalt]");
    }
    shelf.set("[export.default]\ndenied = [\"worktree\"]\n");
    refused(&["rows"], "settings.toml");
    shelf.set("[export.default]\ndeny = [\"at\"]\n");
    refused(&["spans"], "`at`");
}

#[test]
fn the_state_of_the_intake_is_kept_and_an_input_that_was_not_read_counts_once() {
    let shelf = Shelf::of("intake", "unreadable");
    let counted = |shelf: &Shelf| -> u32 {
        let said = shelf.ok(&["report"]);
        let mut lines = said.lines();
        let line = lines.find_map(|line| line.strip_prefix("inputs that could not be read: "));
        line.unwrap().parse().unwrap()
    };
    let before = counted(&shelf);
    assert!(before > 0);
    shelf.ok(&["import", &format!("{FIXTURES}/unreadable")]);
    assert_eq!(counted(&shelf), before);
}

/// An earlier version could not read a line that this one reads: the import finds it again.
#[test]
fn an_input_that_an_import_reads_since_is_reported_no_more() {
    let (shelf, records) = records_of("read_since");
    let line = response("r1", None, "");
    write_records(&records, &[line.clone(), "not json".to_string()]);
    import(&shelf, &records);
    let calls = common::store(&shelf.ledger).path().join("call.db");
    let digest: String = Sha256::digest(&line)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let db = rusqlite::Connection::open(calls).unwrap();
    let kept = "INSERT INTO unread VALUES (?1, ?2, 'record', 'a form not known', 1)";
    db.execute(kept, (&digest, line.len() as i64)).unwrap();
    drop(db);
    let report = || shelf.ok(&["report"]);
    assert!(report().contains("inputs that could not be read: 2\n"));
    assert!(report().contains(&digest));

    import(&shelf, &records);
    let said = report();
    assert!(
        said.contains("inputs that could not be read: 1\n"),
        "{said}"
    );
    assert!(!said.contains(&digest), "{said}");
}

#[test]
fn an_input_that_was_not_read_is_told_by_its_line_and_by_its_digest() {
    let shelf = Shelf::of("told", "unreadable");
    let file = format!("{FIXTURES}/unreadable/c1000000-0000-4000-8000-000000000000.jsonl");
    let records = std::fs::read_to_string(&file).unwrap();
    // The third line of the fixture is not JSON.
    let line = records.lines().nth(2).unwrap();

    let again = shelf.run(&["import", &format!("{FIXTURES}/unreadable")]);
    let said = String::from_utf8(again.stderr).unwrap();
    assert!(
        said.contains(&format!("tokenprobe: {file}, line 3, could not be read: ")),
        "{said}"
    );

    let digest: String = Sha256::digest(line)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let state = shelf.ok(&["report"]);
    let named = state
        .lines()
        .find(|named| named.ends_with(&digest))
        .unwrap();
    assert!(
        named.starts_with(&format!("    record, {} bytes, received ", line.len())),
        "{state}"
    );

    let kept = shelf.bytes();
    assert!(!kept.contains(FIXTURES), "{kept}");
    assert!(!kept.contains(".jsonl"), "{kept}");
}

#[test]
fn an_import_outlasts_another_process_that_holds_the_ledger_longer_than_a_label_waits() {
    let shelf = Shelf::of("import_waits", "two_prompts");
    let before = shelf.kept();
    let calls = shelf.ledger.with_extension("store").join("call.db");
    let other = rusqlite::Connection::open(calls).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let holding = std::thread::spawn(move || {
        // `label` and `listen` give up after five seconds.
        std::thread::sleep(std::time::Duration::from_secs(7));
        other.execute_batch("COMMIT").unwrap();
    });
    let since = std::time::Instant::now();
    shelf.ok(&["import", &format!("{FIXTURES}/two_prompts")]);
    assert!(since.elapsed() > std::time::Duration::from_secs(5));
    holding.join().unwrap();
    assert_eq!(shelf.kept(), before);
}
