//! The way out of the ledger of JSON lines, as 0.3.0 and the programs after it wrote it.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::common::*;
use serde_json::{Value, json};
use tokenprobe::store::{Step, Store};
use tokenprobe_core::domain::call::{Answers, Call, How, Run, Source, Unasked};
use tokenprobe_core::domain::evidence::Strength;
use tokenprobe_core::domain::group::Group;
use tokenprobe_core::domain::label::Subject;
use tokenprobe_core::domain::provided;
use tokenprobe_core::domain::seen::{Sight, Stood};
use tokenprobe_core::domain::subagent::{Parent, Subagent};
use tokenprobe_core::domain::words::{
    AccountId, ChartId, CommitHash, GroupName, RulesId, VersionId,
};
use tokenprobe_core::ports::{
    Aggregate, CallRepository, ChartRepository, GroupRepository, LabelRepository, PriceRepository,
    RulesRepository, SubagentRepository, Written,
};

/// The id of a number, as the ledger has it.
fn id(number: u128) -> String {
    let digits = format!("{number:032x}");
    let cuts = [0..8, 8..12, 12..16, 16..20, 20..32];
    cuts.map(|cut| &digits[cut]).join("-")
}

/// One line for each of these batches of entries.
fn lines(batches: &[Vec<Value>]) -> String {
    let line = |entries: &Vec<Value>| format!("{}\n", json!({ "v": 1, "entries": entries }));
    batches.iter().map(line).collect()
}

fn write(ledger: &Path, text: &str) {
    fs::create_dir_all(ledger.parent().unwrap()).unwrap();
    fs::write(ledger, text).unwrap();
}

/// What an older program that still runs adds.
fn append(ledger: &Path, text: &str) {
    let mut file = OpenOptions::new().append(true).open(ledger).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

fn called(call: &str, prompt: Option<&str>, agent: Option<&str>) -> Value {
    let mut entry = json!({
        "path": "record", "id": call, "session": "s",
        "input": 1, "output": 2, "cache_read": 3, "cache_write": 4,
    });
    if let Some(prompt) = prompt {
        entry["prompt"] = prompt.into();
    }
    if let Some(agent) = agent {
        entry["agent"] = json!({ "id": agent });
    }
    json!({ "call": entry })
}

fn asked(call: &str, tool_call: &str) -> Value {
    json!({ "link": { "asked": { "tool_call": tool_call, "call": call, "tool": "Bash" } } })
}

fn grouped(name: &str, tags: &[&str]) -> Value {
    json!({ "group": { "name": name, "tags": tags } })
}

fn labelled(number: u128, subject: Value, says: Value, replaces: Option<u128>) -> Value {
    let mut entry = json!({
        "id": id(number), "subject": subject, "says": says, "by": "agent",
        "at_unix_nanos": 5, "strength": "record",
    });
    if let Some(replaces) = replaces {
        entry["replaces"] = id(replaces).into();
    }
    json!({ "label": entry })
}

fn versioned(chart: u128, version: u128, after: Option<u128>, changes: Value) -> Value {
    json!({ "chart": { "versioned": { "chart": id(chart), "version": {
        "id": id(version), "after": after.map(id), "by": "owner", "at_unix_nanos": 1,
        "changes": changes,
    }}}})
}

fn added(account: u128, name: &str) -> Value {
    json!([{ "add": { "account": id(account), "name": name, "parent": null, "tags": ["a"] } }])
}

fn calls(store: &Store) -> Vec<Call> {
    let calls = store.calls();
    let sessions = calls.sessions().unwrap();
    let mut all = calls.of_sessions(&sessions).unwrap();
    all.extend(calls.held(&calls.only_named().unwrap()).unwrap());
    all
}

/// The commits of tool calls that no call of the ledger asked for.
fn unasked(commits: &[(&str, &str)]) -> Unasked {
    let mut all = Unasked::default();
    for (tool_call, hash) in commits {
        all.made(tool(tool_call), CommitHash::new(hash).unwrap(), None);
    }
    all
}

fn subagents(store: &Store) -> Vec<Subagent> {
    let one = BTreeSet::from([session("s")]);
    store.subagents().of_sessions(&one).unwrap()
}

fn groups(store: &Store) -> Vec<Group> {
    store.groups().all().unwrap()
}

fn group(name: &str, tags: &[&str]) -> Group {
    let tags = tags.iter().map(|text| tag(text)).collect();
    Group::kept(GroupName::new(name).unwrap(), tags)
}

/// Every fact there is of calls and subagents, an entry each.
fn facts() -> Vec<Value> {
    vec![
        called("main", Some("p"), None),
        called("inner", Some("later"), Some("a")),
        asked("main", "start"),
        asked("main", "commit"),
        json!({ "link": { "started": {
            "session": "s", "agent": "a", "by": { "tool_call": "start", "agent": null },
        }}}),
        json!({ "link": { "started": {
            "session": "s", "agent": "b", "by": { "tool_call": "deep", "agent": "a" },
        }}}),
        json!({ "link": { "started": { "session": "s", "agent": "c", "by": null } } }),
        json!({ "link": { "used_in_main": {
            "session": "s", "tool_call": "start", "prompt": "p", "to": null,
        }}}),
        json!({ "link": { "used_in_main": {
            "session": "s", "tool_call": "commit", "prompt": "p", "to": "a",
        }}}),
        json!({ "link": { "used_in_agent": {
            "session": "s", "tool_call": "deep", "agent": "a", "answers": "opening",
        }}}),
        json!({ "link": { "continues": { "session": "s", "prompt": "p", "tool_call": "before" } } }),
        json!({ "link": { "continues": { "session": "s", "prompt": "none", "tool_call": "x" } } }),
        json!({ "link": { "answered": {
            "session": "s", "agent": "a", "call": "inner", "answers": { "later": { "prompt": "p" } },
        }}}),
        json!({ "made": { "tool_call": "commit", "commit": "a1b2", "how": "cherry_picked" } }),
        json!({ "made": { "tool_call": "unknown", "commit": "c3d4" } }),
        json!({ "made_in": { "call": "main", "branch": "main", "repo": "r" } }),
        json!({ "made_in_skill": { "call": "main", "skill": "k", "loaded_by": "start" } }),
        json!({ "worked_on": { "call": "main", "tool_call": "commit", "worktree": "w" } }),
        json!({ "unread": {
            "digest": "d", "size": 9, "path": "record", "why": "no JSON", "at_unix_nanos": 1,
        }}),
    ]
}

#[test]
fn every_fact_of_a_call_and_a_subagent_comes_in_where_it_belongs() {
    let ledger = ledger("old-facts");
    write(&ledger, &lines(&[facts()]));
    let store = store(&ledger);
    store.migration().finish().unwrap();

    let calls = calls(&store);
    let of = |id: &str| calls.iter().find(|one| one.id() == &call(id)).unwrap();
    assert_eq!(calls.len(), 2);
    let main = of("main");
    assert_eq!(main.statements().next().unwrap().run, Run::Main);
    let row = Stood::of(Sight::Unseen, main.sites()).site();
    assert_eq!(row.branch.unwrap().as_str(), "main");
    assert_eq!(main.skill().unwrap().by, Some(tool("start")));
    let notices: Vec<_> = main.notices().iter().map(|notice| &notice.of).collect();
    assert_eq!(notices, [&tool("before")]);
    let made = &main.tool_calls()[&tool("commit")];
    assert_eq!(made.tool().unwrap().as_str(), "Bash");
    assert_eq!(made.commits()[0].how, Some(How::CherryPicked));
    assert_eq!(made.messaged(), &BTreeSet::from([agent("a")]));
    assert_eq!(made.places().len(), 1);
    assert_eq!(main.tool_calls().len(), 2);
    let answers = &of("inner").every_answer()[&key("s", "a")];
    let later = Answers::Later(Some(prompt("p")));
    assert_eq!(answers.each().collect::<Vec<_>>(), [&later]);

    let subagents = subagents(&store);
    let [a, b, c] = subagents.as_slice() else {
        panic!("{subagents:?}")
    };
    assert_eq!(a.starter(), Ok((&tool("start"), Strength::Record)));
    assert_eq!(a.parent(), Ok(&Parent::Main));
    assert_eq!(a.beginning(), Ok(&prompt("p")));
    assert_eq!(b.parent(), Ok(&Parent::Agent(agent("a"))));
    assert!(b.beginning().is_err());
    assert_eq!(c, &Subagent::named(key("s", "c")));

    // Nothing says which call asked for it: it is held all the same, and it alone.
    let alone = unasked(&[("unknown", "c3d4")]);
    assert_eq!(store.calls().unasked().unwrap(), alone);

    assert_eq!(store.calls().unread().unwrap().len(), 1);
    let passed = store.passed_over(Aggregate::Call).unwrap();
    assert_eq!(passed, Default::default());
}

#[test]
fn the_order_of_the_facts_and_how_they_are_cut_up_change_nothing() {
    let made = |name: &str, batches: &[Vec<Value>], at_a_time: usize| {
        let ledger = ledger(name);
        write(&ledger, "");
        let store = store(&ledger);
        for batches in batches.chunks(at_a_time) {
            append(&ledger, &lines(batches));
            store.migration().finish().unwrap();
        }
        let unasked = store.calls().unasked().unwrap();
        (calls(&store), unasked, subagents(&store))
    };
    let each: Vec<Vec<Value>> = facts().into_iter().map(|fact| vec![fact]).collect();
    let turned: Vec<Vec<Value>> = each.iter().rev().cloned().collect();
    let twice: Vec<Vec<Value>> = each.iter().chain(&each).cloned().collect();
    let whole = made("old-whole", &[facts()], 1);
    assert_eq!(made("old-each", &each, 1), whole);
    assert_eq!(made("old-turned", &turned, 1), whole);
    assert_eq!(made("old-turned-at-once", &turned, each.len()), whole);
    assert_eq!(made("old-twice", &twice, 3), whole);
}

/// REQ-4: what an event alone tells is not taken from a record, and that it was there is said. The
/// rest of the call is taken in.
#[test]
fn a_cost_or_a_purpose_a_record_says_is_passed_over_and_said() {
    let ledger = ledger("old-beside");
    let with = |id: &str, path: &str, name: &str, value: &str| {
        let mut entry = called(id, None, None);
        entry["call"]["path"] = path.into();
        entry["call"][name] = value.into();
        vec![entry]
    };
    write(
        &ledger,
        &lines(&[
            with("event", "event", "reported_cost", "0.1"),
            with("cost", "record", "reported_cost", "0.1"),
            with("purpose", "record", "purpose", "title"),
        ]),
    );
    let store = store(&ledger);
    store.migration().finish().unwrap();
    let calls = calls(&store);
    let from = |id: &str| {
        let of = calls.iter().find(|one| one.id() == &call(id)).unwrap();
        of.statements().next().unwrap().from.clone()
    };
    assert!(matches!(from("event"), Source::Event { cost: Some(_), .. }));
    assert_eq!(
        (from("cost"), from("purpose")),
        (Source::Record, Source::Record)
    );
    let passed = store.passed_over(Aggregate::Call).unwrap().damaged;
    let at: Vec<u64> = passed.iter().map(|damaged| damaged.line).collect();
    assert_eq!(at, [2, 3]);
    assert!(passed[0].why.contains("an event alone"), "{passed:?}");
}

#[test]
fn the_charts_the_rules_the_prices_and_the_labels_come_in_before_they_are_asked_for() {
    let ledger = ledger("old-few");
    let account = json!({ "account": { "chart": id(1), "version": id(2), "account": id(3) } });
    let rates = json!({
        "input": "2.5", "output": "15", "cache_read": "0.25",
        "cache_write_five_minutes": "3.125", "cache_write_one_hour": "5",
    });
    write(
        &ledger,
        &lines(&[
            vec![
                json!({ "chart": { "opened": { "id": id(1), "name": "own" } } }),
                versioned(1, 2, None, added(3, "fix")),
                json!({ "chart": { "used": id(1) } }),
            ],
            vec![json!({ "chart": { "renamed": { "chart": id(1), "name": "ours" } } })],
            vec![json!({ "rules": {
                "id": id(4), "by": "owner", "at_unix_nanos": 1, "chart": id(1),
                "rules": [{ "name": "titles", "purpose": "title", "account": id(3) }],
            }})],
            vec![json!({ "prices": {
                "line": "own", "basis": "a page", "by": "owner", "at_unix_nanos": 1,
                "prices": [{ "model": "m", "rates": rates, "over": [200, rates] }],
            }})],
            vec![
                labelled(5, json!({ "prompt": "p" }), account, None),
                labelled(
                    6,
                    json!({ "made_with": "t" }),
                    json!({ "tag": "issue:1" }),
                    None,
                ),
                labelled(7, json!({ "prompt": "p" }), json!("no_account"), Some(5)),
            ],
            vec![grouped("g", &["a"])],
        ]),
    );
    let store = store(&ledger);

    let charts = store.charts().all().unwrap();
    assert_eq!(charts.len(), 1);
    assert_eq!(charts[0].name().as_str(), "ours");
    assert_eq!(charts[0].last(), Some(VersionId::of(2)));
    assert!(charts[0].give(AccountId::of(3)).is_ok());
    let used = store.charts().in_use().unwrap().unwrap();
    assert_eq!(used.chart(), ChartId::of(1));

    let rules = store.rules().in_place().unwrap().unwrap();
    assert_eq!(rules.id(), RulesId::of(4));
    assert_eq!(rules.rules()[0].account(), AccountId::of(3));
    let prices = store.prices().all().unwrap();
    assert_eq!(prices[0].prices()[0].rates.input.to_string(), "2.5");
    assert_eq!(prices[0].prices()[0].over.as_ref().unwrap().0, 200);
    assert_eq!(groups(&store), [group("g", &["a"])]);

    let of = |subject: Subject| {
        let mut sets = store.labels().of(&on(&[subject])).unwrap();
        sets.swap_remove(0)
    };
    assert!(!gives_account(&of(Subject::Prompt(prompt("p")))));
    assert_eq!(of(Subject::Prompt(prompt("p"))).holding().count(), 1);
    assert_eq!(of(Subject::MadeWith(tool("t"))).holding().count(), 1);
    // None of it asked for the calls.
    assert!(!store.path().join("call.db").exists());
    assert!(!store.path().join("subagent.db").exists());
}

#[test]
fn a_label_goes_on_from_the_last_one_of_the_ledger_and_the_ledger_is_not_touched() {
    let ledger = ledger("old-label");
    let text = lines(&[
        vec![labelled(
            1,
            json!({ "session": "s" }),
            json!({ "tag": "a" }),
            None,
        )],
        vec![called("c", None, None)],
    ]);
    write(&ledger, &text);
    let store = store(&ledger);
    let mut labels = store.labels();
    let subject = on(&[Subject::Session(session("s"))]);
    let before = labels.of(&subject).unwrap();
    let next = batch(before.clone(), &["#b"], 10);
    assert_eq!(labels.add(next).unwrap(), Written::Kept);
    assert_eq!(labels.of(&subject).unwrap()[0].holding().count(), 2);
    assert_eq!(fs::read_to_string(&ledger).unwrap(), text);

    // An older program that still runs takes the tag back meanwhile, so what was read is stale.
    let back = labelled(
        2,
        json!({ "session": "s" }),
        json!({ "no_tag": "a" }),
        Some(1),
    );
    append(&ledger, &lines(&[vec![back]]));
    let stale = batch(before, &["#a"], 20);
    assert_eq!(labels.add(stale).unwrap(), Written::Moved);
}

/// That nothing is at its path is the one thing that says there is no ledger.
#[test]
fn a_ledger_that_cannot_be_looked_at_is_said_and_not_taken_for_none() {
    let said = |store: &Store, why: &str| {
        let whole = format!("reading the ledger {} failed: {why}", store.old().display());
        for failed in [
            store.groups().all().unwrap_err(),
            store.calls().sessions().unwrap_err(),
            store.migration().step().unwrap_err(),
        ] {
            let failed = failed.why.to_string();
            assert!(failed.contains(&whole), "{failed}");
        }
        assert!(!store.path().exists());
    };
    let ledger = ledger("old-no-file");
    fs::create_dir_all(&ledger).unwrap();
    said(&store(&ledger), "it is no file");
    fs::remove_dir(&ledger).unwrap();
    assert_eq!(groups(&store(&ledger)), []);

    #[cfg(unix)]
    {
        // Its links lead back to it.
        std::os::unix::fs::symlink(&ledger, &ledger).unwrap();
        let why = fs::metadata(&ledger).unwrap_err().to_string();
        said(&store(&ledger), &why);
    }
}

#[test]
fn a_write_that_is_cut_off_is_left_until_its_line_is_whole() {
    let ledger = ledger("old-cut");
    let whole = lines(&[vec![grouped("one", &["a"])], vec![grouped("two", &["a"])]]);
    let cut = whole.len() - 9;
    write(&ledger, &whole[..cut]);
    let store = store(&ledger);
    let one = || group("one", &["a"]);
    assert_eq!(groups(&store), [one()]);
    assert_eq!(groups(&store), [one()]);
    assert_eq!(
        store.passed_over(Aggregate::Group).unwrap(),
        Default::default()
    );
    append(&ledger, &whole[cut..]);
    assert_eq!(groups(&store), [one(), group("two", &["a"])]);
}

#[test]
fn what_cannot_be_read_is_passed_over_and_said_and_the_rest_comes_in() {
    let ledger = ledger("old-damaged");
    let mut text = lines(&[
        vec![grouped("one", &["a"]), grouped("bad", &["a tag"])],
        vec![json!({ "of_a_newer_one": {} }), called("c", None, None)],
    ]);
    text.push_str("{\"v\":1,\"entries\":[{\"group\":{ half a line\n");
    text.push_str(&lines(&[
        vec![grouped("two", &["a"])],
        // A version that follows one that was lost, and a chart that was.
        vec![
            json!({ "chart": { "opened": { "id": id(1), "name": "own" } } }),
            versioned(1, 3, Some(2), added(4, "fix")),
        ],
        vec![json!({ "chart": { "used": id(9) } })],
    ]));
    write(&ledger, &text);
    let store = store(&ledger);
    store.migration().finish().unwrap();

    assert_eq!(groups(&store), [group("one", &["a"]), group("two", &["a"])]);
    assert_eq!(calls(&store).len(), 1);
    let lines_of = |of: Aggregate| -> Vec<u64> {
        let passed = store.passed_over(of).unwrap();
        passed.damaged.iter().map(|damaged| damaged.line).collect()
    };
    assert_eq!(lines_of(Aggregate::Group), [1, 3]);
    assert_eq!(lines_of(Aggregate::Chart), [5, 6]);
    assert_eq!(store.passed_over(Aggregate::Call).unwrap().unknown, 1);
    assert_eq!(store.charts().all().unwrap()[0].last(), None);
    assert!(store.charts().in_use().unwrap().is_none());
}

/// Lines and entries of every length, many more bytes than are read at once, so that some of them
/// stand across each place where a read ends.
#[test]
fn every_entry_comes_in_wherever_a_read_ends() {
    const CALLS: usize = 4000;
    let ledger = ledger("old-long");
    let number = |entry: usize| format!("c{entry}");
    let entry = |of: usize| {
        let mut entry = called(&number(of), Some("a \"{[\\\" p"), None);
        entry["call"]["model"] = "m".repeat(1 + of % 200).into();
        entry
    };
    // Each call on a line of its own, with a line that is cut off in the middle between some.
    let mut text = String::new();
    let mut broken = Vec::new();
    for of in 0..CALLS {
        text.push_str(&lines(&[vec![entry(of)]]));
        if of % 1000 == 7 {
            text.push_str("{\"v\":1,\"entries\":[{\"call\":{\"id\":\"half\n");
            broken.push(text.lines().count() as u64);
        }
    }
    // All on one line.
    let others: Vec<Value> = (CALLS..2 * CALLS).map(entry).collect();
    text.push_str(&lines(&[others]));
    // As JSON is written elsewhere, with spaces.
    let spaced = r#"{"v": 1, "entries": [{"call": {"path": "event", "id": "last", "session": "s", "input": 1, "output": 1, "cache_read": 0, "cache_write": 0}}, {"label": {"id": "00000000-0000-0000-0000-000000000001", "subject": {"session": "s"}, "says": {"tag": "a"}, "by": "me", "at_unix_nanos": 1, "strength": "record"}}]}"#;
    text.push_str(spaced);
    text.push('\n');
    write(&ledger, &text);
    let store = store(&ledger);
    store.migration().finish().unwrap();

    let ids: BTreeSet<String> = calls(&store)
        .iter()
        .map(|one| one.id().to_string())
        .collect();
    let mut expected: BTreeSet<String> = (0..2 * CALLS).map(number).collect();
    expected.insert("last".into());
    assert_eq!(ids, expected);
    let passed = store.passed_over(Aggregate::Call).unwrap().damaged;
    let at: Vec<u64> = passed.iter().map(|damaged| damaged.line).collect();
    assert_eq!(at, broken);
    assert_eq!(store.labels().all().unwrap().len(), 1);
}

#[test]
fn another_ledger_in_its_place_puts_nothing_back_that_was_written_since() {
    let ledger = ledger("old-replaced");
    let first = vec![
        vec![grouped("g", &["old"])],
        vec![json!({ "chart": { "opened": { "id": id(1), "name": "own" } } })],
        vec![json!({ "chart": { "renamed": { "chart": id(1), "name": "ours" } } })],
        vec![called("c", None, None)],
    ];
    write(&ledger, &lines(&first));
    let store = store(&ledger);
    store.migration().finish().unwrap();
    let now = Group::say(
        None,
        GroupName::new("g").unwrap(),
        BTreeSet::from([tag("#new")]),
    );
    store.groups().put(now.unwrap()).unwrap();
    let name = || store.charts().all().unwrap()[0].name().to_string();
    assert_eq!(name(), "ours");

    // The lines stand elsewhere in the file, and one is new.
    let mut moved = vec![vec![called("before", None, None)]];
    moved.extend(first);
    moved.push(vec![grouped("h", &["old"])]);
    write(&ledger, &lines(&moved));
    store.migration().finish().unwrap();
    assert_eq!(groups(&store), [group("g", &["new"]), group("h", &["old"])]);
    assert_eq!(name(), "ours");
    assert_eq!(calls(&store).len(), 2);
    assert_eq!(
        store.passed_over(Aggregate::Chart).unwrap(),
        Default::default()
    );
}

#[test]
fn the_shipped_chart_can_be_the_one_that_was_chosen_last() {
    let ledger = ledger("old-shipped");
    let shipped = provided::CHART.number();
    write(
        &ledger,
        &lines(&[
            vec![
                json!({ "chart": { "opened": { "id": id(1), "name": "own" } } }),
                json!({ "chart": { "used": id(1) } }),
            ],
            vec![json!({ "chart": { "used": id(shipped) } })],
        ]),
    );
    let used = store(&ledger).charts().in_use().unwrap().unwrap();
    assert_eq!(used.chart(), provided::CHART);
}

#[test]
fn a_chart_of_another_ledger_is_taken_in_again_with_more_versions() {
    let ledger = ledger("old-taken");
    let version = |number: u128, after: Option<u128>, changes: Value| {
        json!({
            "id": id(number), "after": after.map(id), "by": "them", "at_unix_nanos": 1,
            "changes": changes,
        })
    };
    let taken = |versions: Vec<Value>| json!({ "chart": { "taken": { "id": id(1), "name": "theirs", "versions": versions } } });
    let first = version(2, None, added(3, "fix"));
    let second = version(4, Some(2), added(5, "test"));
    let parted = version(6, None, added(7, "docs"));
    write(
        &ledger,
        &lines(&[
            vec![taken(vec![first.clone()])],
            vec![taken(vec![first, second])],
            vec![taken(vec![parted])],
        ]),
    );
    let store = store(&ledger);
    let chart = store.charts().chart(ChartId::of(1)).unwrap().unwrap();
    assert_eq!(chart.last(), Some(VersionId::of(4)));
    let passed = store.passed_over(Aggregate::Chart).unwrap().damaged;
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].line, 3);
}

#[test]
fn what_is_told_while_the_ledger_still_comes_in_is_joined_to_it() {
    let ledger = ledger("old-meanwhile");
    write(&ledger, &lines(&[facts()]));
    let store = store(&ledger);
    let mut told = Call::named(call("main"));
    told.says(says("s"));
    told.asked_for(tool("new"));
    take(&store, vec![told]);
    assert_eq!(calls(&store).len(), 1);

    let migration = store.migration();
    while migration.step().unwrap() == Step::More {}
    let calls = calls(&store);
    assert_eq!(calls.len(), 2);
    let main = calls.iter().find(|one| one.id() == &call("main")).unwrap();
    assert_eq!(main.tool_calls().len(), 3);
    assert_eq!(migration.step().unwrap(), Step::Done);
}

#[test]
fn processes_that_take_the_ledger_in_at_once_take_each_entry_once() {
    let ledger = ledger("old-at-once");
    let group = |number: usize| vec![grouped("g", &[&format!("t{number}")])];
    let mut batches: Vec<_> = (0..200).map(group).collect();
    batches.push(facts());
    write(&ledger, &lines(&batches));
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let store = store(&ledger);
                assert_eq!(groups(&store), [self::group("g", &["t199"])]);
                store.migration().finish().unwrap();
                assert_eq!(calls(&store).len(), 2);
            });
        }
    });
    let passed = store(&ledger).passed_over(Aggregate::Group).unwrap();
    assert_eq!(passed, Default::default());
}
