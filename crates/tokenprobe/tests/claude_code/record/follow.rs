//! A record that is read on as it grows: it tells at each line what an import tells of it then, and
//! what is taken in on the way comes to the same rows.

use std::process::Command;
use std::time::Duration;

use tokenprobe::adapters::claude_code::record::places::Beside;
use tokenprobe::records::{Following, Found, ReadOn, Records};
use tokenprobe::store::{Mark, Store};
use tokenprobe_core::app::intake;
use tokenprobe_core::domain::words::SessionId;

use super::*;

/// The session the records are named for. What their lines name is another matter.
const SESSION: &str = "51000000-0000-4000-8000-000000000000";

fn session(id: &str) -> SessionId {
    SessionId::new(id).expect("an id")
}

/// A record as it grows: of an agent, with its meta file, or of the session itself.
struct Growing {
    name: String,
    agent: Option<(String, String)>,
    lines: Vec<String>,
}

impl Growing {
    fn of(name: &str, meta: Option<&str>, lines: Vec<String>) -> Growing {
        Growing {
            name: name.to_owned(),
            agent: meta.map(|meta| ("a1".to_owned(), meta.to_owned())),
            lines,
        }
    }
}

/// The directory of Claude Code of a test.
struct Home(PathBuf);

impl Home {
    fn of(name: &str) -> Home {
        let home = Home(fresh(name));
        fs::create_dir_all(home.project()).expect("the directory is made");
        home
    }

    fn project(&self) -> PathBuf {
        self.0.join("projects").join("p")
    }

    fn records(&self) -> Records {
        Records::below(Recorded::ClaudeCode, self.0.clone())
    }

    /// Where the record of an agent is, or that of the session.
    fn file(&self, agent: Option<&str>) -> PathBuf {
        match agent {
            None => self.project().join(format!("{SESSION}.jsonl")),
            Some(agent) => {
                let dir = self.project().join(SESSION).join("subagents");
                fs::create_dir_all(&dir).expect("the directory is made");
                dir.join(format!("agent-{agent}.jsonl"))
            }
        }
    }

    fn put_meta(&self, agent: &str, meta: &str) {
        let file = self.file(Some(agent));
        let name = format!("agent-{agent}.meta.json");
        fs::write(file.with_file_name(name), meta).expect("the meta file is written");
    }

    fn found(&self, agent: Option<&str>) -> Found {
        let looked = self.records().of(Recorded::ClaudeCode, &session(SESSION));
        assert!(looked.refused.is_empty(), "{:?}", looked.refused);
        let is_it = |found: &Found| found.of.run.as_ref().map(AgentId::as_str) == agent;
        looked.found.into_iter().find(is_it).expect("it is found")
    }
}

fn read_on(following: &mut Following, found: &Found) -> ReadOn {
    let repos = Repos::default();
    following
        .read_on(found, Moment::at(0), &repos, &[], &mut || true)
        .expect("it is read")
}

fn told(following: &mut Following, found: &Found) -> Read {
    match read_on(following, found) {
        ReadOn::Told(read) => *read,
        ReadOn::NotReady | ReadOn::Gone | ReadOn::Stopped => panic!("it tells"),
    }
}

fn whole(lines: &[String]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The files of the fixtures, but for the one that has no meta file.
fn fixtures() -> Vec<Growing> {
    let files = list(Path::new(FIXTURES)).expect("listed").files;
    let all = files.iter().filter_map(|file| {
        let name = file.file_name()?.to_str()?;
        let agent = name.strip_prefix("agent-").map(|id| {
            let id = id.trim_end_matches(".jsonl").to_owned();
            let meta = file.with_file_name(format!("agent-{id}.meta.json"));
            fs::read_to_string(meta).ok().map(|meta| (id, meta))
        });
        let agent = match agent {
            Some(None) => return None,
            Some(agent) => agent,
            None => None,
        };
        let lines = fs::read_to_string(file).expect("read");
        Some(Growing {
            name: name.to_owned(),
            agent,
            lines: lines.lines().map(str::to_owned).collect(),
        })
    });
    all.collect()
}

/// What a session said before it started a subagent with a copy of that, with this agent on each line.
fn before_the_start(agent: Option<&str>) -> Vec<String> {
    let start = json!([{ "type": "tool_use", "id": "t0", "name": "Agent",
                         "input": { "prompt": SECRET } }]);
    let text = json!([{ "type": "text", "text": SECRET }]);
    vec![
        line("user", "k0", None, json!({ "promptId": "p0" })),
        response("kx", Some("k0"), "rx", agent, text),
        response("k1", Some("kx"), "r0", agent, start),
    ]
}

/// The record of a subagent that begins with a copy which has a response of its own.
fn copied() -> Growing {
    let mut lines = before_the_start(Some("a1"));
    let result = json!({ "message": {
        "content": [{ "type": "tool_result", "tool_use_id": "t0" }] } });
    lines.push(line("user", "o1", Some("k1"), result));
    lines.push(said("b1", Some("o1"), "r1"));
    let meta = r#"{"agentType":"fork","toolUseId":"t0"}"#;
    Growing::of("grows-copy", Some(meta), lines)
}

/// A compaction of a subagent that names a line which is written after what follows it.
fn compacted_before(name: &str, names: Value) -> Growing {
    let mut lines = compacted_once(names);
    let named = lines.remove(1);
    lines.push(named);
    Growing::of(name, Some(r#"{"toolUseId":"t0"}"#), lines)
}

/// Records of each kind of way.
fn made() -> Vec<Growing> {
    let started = Some(r#"{"toolUseId":"t0"}"#);
    let mut compacted_skills = skills_of_a_session();
    let load = compacted_skills.remove(1);
    compacted_skills.push(load);
    vec![
        copied(),
        Growing::of("grows-stops", started, every_stop().0),
        Growing::of("grows-compacted", started, compacted_once(tail("a1"))),
        compacted_before("grows-tail-later", tail("a1")),
        compacted_before("grows-parent-later", json!({ "logicalParentUuid": "a1" })),
        compacted_before(
            "grows-tail-later-than-parent",
            with(tail("a1"), "logicalParentUuid", "l1"),
        ),
        Growing::of("grows-skills", None, skills_of_a_session()),
        Growing::of("grows-skill-later", None, compacted_skills),
        Growing::of(
            "grows-skills-of-agent",
            started,
            of_agent(&skills_of_a_session()),
        ),
    ]
}

/// The one thing that makes reading on the same as reading again.
#[test]
fn any_number_of_lines_tell_what_a_file_that_ends_there_tells() {
    for Growing { name, agent, lines } in fixtures().into_iter().chain(made()) {
        let home = Home::of("grows");
        if let Some((agent, meta)) = &agent {
            home.put_meta(agent, meta);
        }
        let agent = agent.as_ref().map(|(agent, _)| agent.as_str());
        let file = home.file(agent);
        let mut following = Following::begun();
        let mut same = |at: usize, text: &str, unfinished: bool| {
            fs::write(&file, text).expect("written");
            let read_on = told(&mut following, &home.found(agent));
            assert_eq!(read_on.unfinished, unfinished, "{name}, line {at}");
            let at_once = read(&file);
            assert_eq!(
                format!("{read_on:?}"),
                format!("{at_once:?}"),
                "{name}, line {at}"
            );
        };
        same(0, "", false);
        for at in 0..lines.len() {
            let before = whole(&lines[..at]);
            let next = &lines[at];
            let mut half = next.len() / 2;
            while !next.is_char_boundary(half) {
                half -= 1;
            }
            if half > 0 {
                same(at, &format!("{before}{}", &next[..half]), true);
            }
            same(at + 1, &whole(&lines[..=at]), false);
        }
    }
}

/// The rows of a ledger, without the first line, which says what the fields are.
fn rows(ledger: &Path) -> Vec<Value> {
    let out = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .arg("--ledger")
        .arg(ledger)
        .arg("rows")
        // The settings of whoever runs the test limit nothing here.
        .env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"))
        .env("HOME", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .expect("it runs");
    assert!(out.status.success(), "{out:?}");
    let lines = String::from_utf8(out.stdout).expect("text");
    let lines = lines.lines().skip(1);
    lines
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect()
}

fn take(ledger: &Path, found: &Found, read: Read) {
    let store = Store::of(ledger, Duration::from_secs(20));
    let mark = Mark {
        session: found.of.session.clone(),
        agent: found.of.run.clone(),
        size: found.stamp.size,
        modified: found.stamp.modified,
        // No mark is asked for here.
        beside: 0,
    };
    let mut calls = store.calls_with(mark);
    intake::take(read.told, &mut calls, &mut store.subagents()).expect("taken in");
}

#[test]
fn what_is_taken_in_at_each_line_comes_to_the_rows_of_the_whole_record() {
    for Growing { name, agent, lines } in made() {
        let home = Home::of(&format!("{name}-rows"));
        let (on_the_way, at_once) = (home.0.join("way.jsonl"), home.0.join("once.jsonl"));
        // What started the subagent is on the rows as well.
        if let Some((agent, meta)) = &agent {
            home.put_meta(agent, meta);
            fs::write(home.file(None), whole(&before_the_start(None))).expect("written");
            for ledger in [&on_the_way, &at_once] {
                let found = home.found(None);
                let read = told(&mut Following::begun(), &found);
                take(ledger, &found, read);
            }
        }
        let agent = agent.as_ref().map(|(agent, _)| agent.as_str());
        let file = home.file(agent);
        let mut following = Following::begun();
        for at in 0..=lines.len() {
            fs::write(&file, whole(&lines[..at])).expect("written");
            let found = home.found(agent);
            let read = told(&mut following, &found);
            take(&on_the_way, &found, read);
        }
        let found = home.found(agent);
        take(&at_once, &found, told(&mut Following::begun(), &found));
        let rows_at_once = rows(&at_once);
        assert!(rows_at_once.len() > 1, "{name}");
        assert_eq!(rows(&on_the_way), rows_at_once, "{name}");
    }
}

/// When a second opening comes, the first answer holds: another import would have it the same
/// (ADR-160).
#[test]
fn an_answer_that_was_told_holds_when_a_second_opening_comes() {
    let home = Home::of("two-openings");
    home.put_meta("a1", r#"{"toolUseId":"t0"}"#);
    let mut lines = vec![instruction("l1", None), said("a1", Some("l1"), "r1")];
    let file = home.file(Some("a1"));
    let ledger = home.0.join("ledger.jsonl");
    let mut following = Following::begun();
    let mut look = |lines: &[String], expected: Answers| {
        fs::write(&file, whole(lines)).expect("written");
        let found = home.found(Some("a1"));
        let read = told(&mut following, &found);
        assert_eq!(answers(&read), [("r1", expected)]);
        take(&ledger, &found, read);
        rows(&ledger)
    };
    let before = look(&lines, Answers::Opening);
    lines.push(instruction("l2", None));
    assert_eq!(look(&lines, Answers::Untold), before);
}

#[test]
fn what_a_call_answers_is_not_told_while_the_copy_has_no_end() {
    let Growing { lines, .. } = copied();
    // Only the copied response that was written before the starting tool call.
    let (part, meta) = (&lines[..2], r#"{"agentType":"fork","toolUseId":"t0"}"#);
    let at_once = read_lines("copy-no-end", Some(meta), part);
    let home = Home::of("copy-no-end-followed");
    home.put_meta("a1", meta);
    let mut following = Following::begun();
    fs::write(home.file(Some("a1")), whole(part)).expect("written");
    let followed = told(&mut following, &home.found(Some("a1")));
    for read in [&at_once, &followed] {
        assert_eq!(counts(read), (1, 0));
        assert!(calls(read)["rx"].every_answer().is_empty());
        assert_eq!(
            one_subagent(read).starter(),
            Ok((&tool_call("t0"), Strength::Record))
        );
    }
    fs::write(home.file(Some("a1")), whole(&lines)).expect("written");
    let followed = told(&mut following, &home.found(Some("a1")));
    assert_eq!(
        answers(&followed),
        [
            ("r0", Answers::Copied),
            ("r1", Answers::Opening),
            ("rx", Answers::Copied),
        ]
    );
    // Of another type the first user line is the opening.
    let other = r#"{"agentType":"Explore","toolUseId":"t0"}"#;
    let read = read_lines("no-copy", Some(other), part);
    assert_eq!(answers(&read), [("rx", Answers::Opening)]);
}

/// The meta file can go on to name the tool call after the record was read. What was told until then
/// disputes nothing of it.
#[test]
fn what_a_call_answers_is_not_told_while_the_meta_file_names_no_start() {
    let Growing { lines, .. } = copied();
    let home = Home::of("copy-no-start");
    let (on_the_way, at_once) = (home.0.join("way.jsonl"), home.0.join("once.jsonl"));
    fs::write(home.file(None), whole(&before_the_start(None))).expect("written");
    for ledger in [&on_the_way, &at_once] {
        let found = home.found(None);
        take(ledger, &found, told(&mut Following::begun(), &found));
    }
    let file = home.file(Some("a1"));
    fs::write(&file, whole(&lines)).expect("written");
    home.put_meta("a1", r#"{"agentType":"fork"}"#);
    let mut following = Following::begun();
    let found = home.found(Some("a1"));
    let followed = told(&mut following, &found);
    for read in [&followed, &read(&file)] {
        assert_eq!(counts(read), (3, 0));
        for (id, call) in calls(read) {
            assert!(call.every_answer().is_empty(), "{id}");
        }
    }
    take(&on_the_way, &found, followed);

    home.put_meta("a1", r#"{"agentType":"fork","toolUseId":"t0"}"#);
    set_later(&file.with_file_name("agent-a1.meta.json"));
    let found = home.found(Some("a1"));
    let followed = told(&mut following, &found);
    assert_eq!(
        answers(&followed),
        [
            ("r0", Answers::Copied),
            ("r1", Answers::Opening),
            ("rx", Answers::Copied),
        ]
    );
    take(&on_the_way, &found, followed);
    take(&at_once, &found, told(&mut Following::begun(), &found));
    assert_eq!(rows(&on_the_way), rows(&at_once));
}

#[test]
fn a_record_named_for_an_id_that_cannot_be_used_is_counted_and_not_found() {
    let home = Home::of("unusable-id");
    let text = whole(&[instruction("l1", None)]);
    fs::write(home.file(None), &text).expect("written");
    fs::write(home.file(Some("")), &text).expect("written");
    let run = home
        .project()
        .join(SESSION)
        .join("subagents/workflows/wf_1");
    fs::create_dir_all(&run).expect("the directory is made");
    fs::write(run.join("agent-.jsonl"), &text).expect("written");
    // These are no records of subagents.
    fs::write(run.join("journal.jsonl"), &text).expect("written");
    fs::write(run.join("agent-.meta.json"), "{}").expect("written");
    let mut records = home.records();
    for looked in [
        records.of(Recorded::ClaudeCode, &session(SESSION)),
        records.all(),
    ] {
        assert_eq!(looked.found.len(), 1);
        assert!(looked.refused.is_empty(), "{:?}", looked.refused);
        assert_eq!(looked.unusable, BTreeMap::from([(session(SESSION), 2)]));
    }
}

#[test]
fn a_meta_file_is_waited_for_and_read_again_when_it_is_written_anew() {
    let home = Home::of("meta");
    let file = home.file(Some("a1"));
    fs::write(
        &file,
        whole(&[instruction("l1", None), said("a1", Some("l1"), "r1")]),
    )
    .expect("written");
    let mut following = Following::begun();
    let without = home.found(Some("a1"));
    assert_eq!(without.stamp.beside, Some(Beside::Meta(None).number()));
    assert!(matches!(
        read_on(&mut following, &without),
        ReadOn::NotReady
    ));

    // One that is there and cannot be read makes the lines unread, as at an import.
    home.put_meta("a1", "no json");
    let broken = home.found(Some("a1"));
    assert!(broken.stamp != without.stamp);
    let read_broken = told(&mut following, &broken);
    assert_eq!(read_broken.unread_at.len(), 1);
    assert_eq!(format!("{read_broken:?}"), format!("{:?}", read(&file)));

    // The record stands as it did, and its meta file is another.
    home.put_meta("a1", r#"{"agentType":"Explore","toolUseId":"t0"}"#);
    set_later(&file.with_file_name("agent-a1.meta.json"));
    let mended = home.found(Some("a1"));
    assert_eq!(mended.stamp.size, broken.stamp.size);
    assert!(mended.stamp != broken.stamp);
    let unread = read_broken.told.unread;
    let repos = Repos::default();
    let read = following.read_on(&mended, Moment::at(0), &repos, &unread, &mut || true);
    let Ok(ReadOn::Told(read)) = read else {
        panic!("it tells")
    };
    assert_eq!(answers(&read), [("r1", Answers::Opening)]);
    assert_eq!(
        one_subagent(&read).starter(),
        Ok((&tool_call("t0"), Strength::Record))
    );
    assert_eq!(read.told.read_since.len(), 1);
}

/// A time that no other write of the test has.
fn set_later(file: &Path) {
    let opened = fs::File::options().write(true).open(file).expect("opened");
    let later = std::time::SystemTime::now() + Duration::from_secs(60);
    opened.set_modified(later).expect("set");
}

#[cfg(unix)]
#[test]
fn a_meta_file_the_system_refuses_is_an_error_and_no_missing_one() {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::of("meta-refused");
    home.put_meta("a1", "{}");
    let file = home.file(Some("a1"));
    fs::write(&file, whole(&[instruction("l1", None)])).expect("written");
    let meta = file.with_file_name("agent-a1.meta.json");
    fs::set_permissions(&meta, fs::Permissions::from_mode(0o000)).expect("closed");
    // Whoever may read everything is refused nothing.
    if fs::read(&meta).is_ok() {
        return;
    }
    let repos = Repos::default();
    let found = home.found(Some("a1"));
    let read = Following::begun().read_on(&found, Moment::at(0), &repos, &[], &mut || true);
    assert!(read.is_err());
}

#[test]
fn the_records_of_a_workflow_that_come_after_it_was_run_change_how_the_session_stands() {
    let home = Home::of("workflow-later");
    let (made, agent) = workflow(&home.0.join("made"), "wf_1");
    fs::copy(&made, home.file(None)).expect("copied");
    let mut following = Following::begun();
    let before = home.found(None);
    assert!(told(&mut following, &before).told.subagents.is_empty());

    let run = home
        .project()
        .join(SESSION)
        .join("subagents/workflows/wf_1");
    fs::create_dir_all(&run).expect("the directory is made");
    fs::copy(&agent, run.join("agent-a1.jsonl")).expect("copied");
    let after = home.found(None);
    assert_eq!(after.stamp.size, before.stamp.size);
    assert!(after.stamp != before.stamp);
    let read = told(&mut following, &after);
    assert_eq!(
        one_subagent(&read).starter(),
        Ok((&tool_call("t1"), Strength::Record))
    );
    // The record of the subagent itself is found where it is.
    assert!(matches!(
        read_on(&mut Following::begun(), &home.found(Some("a1"))),
        ReadOn::NotReady
    ));
}

#[test]
fn a_file_that_is_another_than_the_one_read_on_is_read_from_the_first_line() {
    let of = |requests: &[&str]| {
        let each = requests
            .iter()
            .map(|id| response(id, None, id, None, json!([])));
        whole(&each.collect::<Vec<_>>())
    };
    let home = Home::of("rewritten");
    let file = home.file(None);
    let mut following = Following::begun();
    let mut look = |text: String| -> Vec<String> {
        fs::write(&file, text).expect("written");
        set_later(&file);
        let read = told(&mut following, &home.found(None));
        calls(&read).into_keys().map(str::to_owned).collect()
    };
    assert_eq!(look(of(&["r1", "r2"])), ["r1", "r2"]);
    // Cut short, then of the same size and more.
    assert_eq!(look(of(&["r1"])), ["r1"]);
    assert_eq!(look(of(&["r3"])), ["r3"]);
    assert_eq!(look(of(&["r4", "r5"])), ["r4", "r5"]);
    assert_eq!(look(of(&["r4", "r5", "r6"])), ["r4", "r5", "r6"]);
}

#[test]
fn a_reading_that_is_stopped_goes_on_where_it_was() {
    let home = Home::of("stopped");
    let lines = [
        response("a1", None, "r1", None, json!([])),
        response("a2", None, "r2", None, json!([])),
    ];
    fs::write(home.file(None), whole(&lines)).expect("written");
    let found = home.found(None);
    let mut following = Following::begun();
    let mut asked = 0;
    let repos = Repos::default();
    let read = following.read_on(&found, Moment::at(0), &repos, &[], &mut || {
        asked += 1;
        asked < 2
    });
    assert!(matches!(read, Ok(ReadOn::Stopped)));
    let read = told(&mut following, &found);
    assert_eq!(counts(&read), (2, 0));
}

#[test]
fn only_a_session_named_by_a_uuid_is_looked_for_and_no_symlink_is_followed() {
    let home = Home::of("names");
    let text = whole(&[instruction("l1", None)]);
    fs::write(home.file(None), &text).expect("written");
    fs::write(home.project().join("my work.jsonl"), &text).expect("written");
    fs::write(home.0.join("outside.jsonl"), &text).expect("written");
    let mut records = home.records();
    for id in [
        "my work",
        "../../outside",
        "51000000000040008000000000000000",
        "{51000000-0000-4000-8000-000000000000}",
        // As long as a UUID.
        "../../../../../../../../../../../etc",
    ] {
        let looked = records.of(Recorded::ClaudeCode, &session(id));
        assert!(looked.found.is_empty() && looked.refused.is_empty(), "{id}");
    }
    assert_eq!(records.all().found.len(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        const LINKED: &str = "52000000-0000-4000-8000-000000000000";
        let link = home.project().join(format!("{LINKED}.jsonl"));
        symlink(home.0.join("outside.jsonl"), link).expect("linked");
        symlink(home.project(), home.0.join("projects/q")).expect("linked");
        let linked = records.of(Recorded::ClaudeCode, &session(LINKED));
        assert!(linked.found.is_empty());
        assert_eq!(records.all().found.len(), 1);
    }
}

#[test]
fn a_directory_that_is_not_there_has_no_records_and_is_no_failure() {
    let looked = Records::below(Recorded::ClaudeCode, fresh("nowhere").join("gone")).all();
    assert!(looked.found.is_empty() && looked.refused.is_empty());
}

#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_listed_hides_no_other_and_is_named_by_no_path() {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::of("closed");
    fs::write(home.file(None), whole(&[instruction("l1", None)])).expect("written");
    let closed = home.0.join("projects/closed-project");
    fs::create_dir_all(&closed).expect("the directory is made");
    let mode = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode));
    mode(0).expect("closed");
    let is_refused = fs::read_dir(&closed).is_err();
    let looked = home.records().all();
    mode(0o700).expect("opened");
    assert_eq!(looked.found.len(), 1);
    // Whoever may read everything is refused nothing.
    assert_eq!(looked.refused.len(), usize::from(is_refused));
    let said = looked.refused.concat();
    assert!(!said.contains("closed-project"), "{said}");
}
