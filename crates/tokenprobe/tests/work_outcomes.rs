//! What came of a piece of work, run as the program (ADR-111): a linked commit
//! is placed in the piece of work of the tool calls that made it, `outcomes`
//! under a definition of unit `work` says what came of each piece of work, and
//! `work export` writes the works and the commits as the document
//! `tokenprobe.works`.
//!
//! The ledgers are made from records the test writes: a main run of one
//! session whose call in each prompt holds one Bash tool use, and, for the
//! tests of a subagent, a subagent's run started by a tool call of the first
//! prompt. Each prompt is submitted under the piece of work the test names, as
//! the hook of a submitted prompt stamps it. The commit sightings are written
//! by the core from the test, in the forms a hook keeps (ADR-75): the output
//! printed a short hash, an entry was added in the call's span, or a journal
//! could not be read. The repository is made with the real `git`; every test
//! passes without checking anything where git is missing.
#![cfg(feature = "cli")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::{Value, json};
use tokenprobe::app::ports::AdapterId;
use tokenprobe::app::ports::hook::SightingStore;
use tokenprobe::domain::commit::{
    Candidate, CommitHash, EntryKind, HashLookup, JournalEntry, ObjectHash, ShortHash,
};
use tokenprobe::domain::ids::{AgentId, SessionId, ToolCallId};
use tokenprobe::domain::journal::{
    HeadMarks, JournalId, JournalMark, JournalPlace, JournalsNow, NoPositionAtMark, Position, Tail,
};
use tokenprobe::domain::link::sighting::{
    CallEnd, CallSpan, CommitSighting, Printed, SightedCall, SightingContent,
};
use tokenprobe::domain::nonempty::NonEmpty;
use tokenprobe::domain::observation::{SeenPlace, SeenRun};
use tokenprobe::domain::time::Timestamp;
use tokenprobe::infra::fact_store::files::FileLedger;

const SESSION: &str = "e1000000-0000-4000-8000-000000000000";
/// The prompts of the main run, in order.
const PROMPTS: [&str; 4] = [
    "e1000000-0000-4000-8000-0000000000b1",
    "e1000000-0000-4000-8000-0000000000b2",
    "e1000000-0000-4000-8000-0000000000b3",
    "e1000000-0000-4000-8000-0000000000b4",
];
/// The Bash tool call of the main run's call in each prompt.
const TOOLS: [&str; 4] = [
    "toolu_e1000000000000000000001",
    "toolu_e1000000000000000000002",
    "toolu_e1000000000000000000003",
    "toolu_e1000000000000000000004",
];
/// The main run's call in each prompt.
const REQUESTS: [&str; 4] = [
    "req_e10200000000000000000001",
    "req_e10200000000000000000002",
    "req_e10200000000000000000003",
    "req_e10200000000000000000004",
];
/// The subagent, the tool call of the first prompt that started it, its call
/// answering its opening instruction and the Bash tool call of that call.
const AGENT: &str = "ae100000000000001";
const STARTED_BY: &str = "toolu_e1000000000000000000011";
const AGENT_REQUEST: &str = "req_e10200000000000000000011";
const AGENT_TOOL: &str = "toolu_e1000000000000000000012";
/// A Bash tool call of the subagent no record holds the tool use of.
const AGENT_TOOL_NOT_SEEN: &str = "toolu_e1000000000000000000013";
/// The method an estimate names.
const METHOD: &str = "window-1";

// ---- the program ---------------------------------------------------------------------

/// Whether git can be run.
fn git_is_there() -> bool {
    Command::new("git")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// An empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("work_outcomes")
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

/// What a run of the program left.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

// ---- the repository ------------------------------------------------------------------

/// `git args` in `dir`, isolated from the settings of the user and the system.
fn git(dir: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(|name| name.starts_with("GIT_")) {
            command.env_remove(name);
        }
    }
    command
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .env("GIT_AUTHOR_DATE", "2026-12-12T00:00:00+0000")
        .env("GIT_COMMITTER_DATE", "2026-12-12T00:00:00+0000")
        .args(args);
    let output = command.output().expect("git is started");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("UTF-8")
        .trim()
        .to_owned()
}

fn commit_on(dir: &Path, message: &str) -> String {
    git(dir, &["commit", "--allow-empty", "-m", message]);
    git(dir, &["rev-parse", "HEAD"])
}

/// The commits of the repository: on main, on the branch `dropped`, on the
/// branch `wip`, and a second on main.
struct Repo {
    dir: PathBuf,
    on_main: String,
    dropped: String,
    wip: String,
    also_main: String,
}

fn repository(dir: &Path) -> Repo {
    let repo = dir.join("repo");
    fs::create_dir_all(&repo).expect("made");
    git(&repo, &["init", "-b", "main"]);
    let on_main = commit_on(&repo, "on main");
    git(&repo, &["switch", "-c", "dropped"]);
    let dropped = commit_on(&repo, "dropped");
    git(&repo, &["switch", "main"]);
    git(&repo, &["switch", "-c", "wip"]);
    let wip = commit_on(&repo, "work in progress");
    git(&repo, &["switch", "main"]);
    let also_main = commit_on(&repo, "also on main");
    Repo {
        dir: repo,
        on_main,
        dropped,
        wip,
        also_main,
    }
}

// ---- the records -----------------------------------------------------------------------

/// The uuid of the line `n` of the records.
fn line_id(n: u32) -> String {
    format!("e1000000-0000-4000-8000-{n:012x}")
}

/// A user line `n` of the record of `agent` (none: the main run) carrying
/// `prompt`, with no parent when `parent` is none.
fn user_line(n: u32, parent: Option<u32>, agent: Option<&str>, prompt: &str) -> Value {
    let mut line = json!({
        "type": "user",
        "uuid": line_id(n),
        "parentUuid": parent.map(line_id),
        "sessionId": SESSION,
        "timestamp": "2026-12-02T05:00:00.000Z",
        "promptId": prompt,
        "message": {"role": "user", "content": "placeholder"},
    });
    if let Some(agent) = agent {
        line["agentId"] = json!(agent);
        line["isSidechain"] = json!(true);
    }
    line
}

/// A response `request` of the record of `agent` (none: the main run), line
/// `n` after line `parent`, whose content is `content`.
fn response_line(n: u32, parent: u32, request: &str, agent: Option<&str>, content: Value) -> Value {
    let mut line = json!({
        "type": "assistant",
        "uuid": line_id(n),
        "parentUuid": line_id(parent),
        "sessionId": SESSION,
        "timestamp": "2026-12-02T05:00:01.000Z",
        "requestId": request,
        "message": {
            "id": format!("msg_{request}"),
            "model": "model-a",
            "role": "assistant",
            "content": content,
            "stop_reason": "tool_use",
            "usage": {"input_tokens": 1, "output_tokens": 2,
                      "cache_read_input_tokens": 3, "cache_creation_input_tokens": 4}
        }
    });
    if let Some(agent) = agent {
        line["agentId"] = json!(agent);
        line["isSidechain"] = json!(true);
    }
    line
}

/// A Bash tool use `id`.
fn bash(id: &str) -> Value {
    json!({"type": "tool_use", "id": id, "name": "Bash",
           "input": {"command": "placeholder"}})
}

/// The records of the session: in each of the four prompts the main run makes
/// one call holding the Bash tool use of that prompt. With `agent`, the call of
/// the first prompt also starts [`AGENT`] with [`STARTED_BY`], and the record of
/// [`AGENT`] holds its opening instruction and the call answering it, which
/// holds the Bash tool use [`AGENT_TOOL`]; its two lines are written in the
/// order `agent` gives (a permutation of `[0, 1]`).
fn records(agent: Option<[usize; 2]>) -> Vec<(String, String)> {
    let mut main = Vec::new();
    let mut parent = None;
    for (at, prompt) in PROMPTS.iter().enumerate() {
        let n = u32::try_from(at).expect("small") * 2 + 1;
        main.push(user_line(n, parent, None, prompt));
        let mut content = vec![bash(TOOLS[at])];
        if at == 0 && agent.is_some() {
            content.push(
                json!({"type": "tool_use", "id": STARTED_BY, "name": "Agent",
                                "input": {"description": "placeholder", "prompt": "placeholder"}}),
            );
        }
        main.push(response_line(n + 1, n, REQUESTS[at], None, json!(content)));
        parent = Some(n + 1);
    }
    let jsonl = |lines: Vec<&Value>| {
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    let mut files = vec![(format!("{SESSION}.jsonl"), jsonl(main.iter().collect()))];
    if let Some(order) = agent {
        let of_agent = [
            user_line(101, None, Some(AGENT), PROMPTS[0]),
            response_line(
                102,
                101,
                AGENT_REQUEST,
                Some(AGENT),
                json!([bash(AGENT_TOOL)]),
            ),
        ];
        files.push((
            format!("{SESSION}/subagents/agent-{AGENT}.jsonl"),
            jsonl(order.iter().map(|at| &of_agent[*at]).collect()),
        ));
        files.push((
            format!("{SESSION}/subagents/agent-{AGENT}.meta.json"),
            json!({"agentType": "general-purpose", "description": "placeholder",
                   "toolUseId": STARTED_BY})
            .to_string(),
        ));
    }
    files
}

// ---- what a hook keeps ----------------------------------------------------------------

fn hash_of(text: &str) -> CommitHash {
    CommitHash::from_object(ObjectHash::try_from(text).expect("a full hash"))
}

/// The main run of the session, or the run of `agent`.
fn run_of(agent: Option<&str>) -> SeenRun {
    let place = match agent {
        None => SeenPlace::Main,
        Some(id) => SeenPlace::Agent(AgentId::try_from(id).expect("valid")),
    };
    SeenRun::new(SessionId::try_from(SESSION).expect("valid"), place)
}

/// The short hash of `commit` printed in the output, as the repository
/// answered it.
fn printed(commit: &str) -> Printed {
    let short = ShortHash::try_from(&commit[..7]).expect("7 hex digits");
    Printed::Answered(
        HashLookup::new(short, vec![Candidate::Commit(hash_of(commit))]).expect("a prefix"),
    )
}

/// A call that succeeded and whose output printed the short hashes of
/// `commits`.
fn printing(commits: &[&str]) -> CallEnd {
    CallEnd::Succeeded(commits.iter().copied().map(printed).collect())
}

/// The span of a call over the one journal `journal`, marked with `mark`,
/// whose entries from the place of the mark are `tail`.
fn span_of(journal: u8, mark: JournalMark, tail: Vec<JournalEntry>) -> CallSpan {
    let marks = HeadMarks::new(NonEmpty::with_head(
        (JournalId::from_sha256(&[journal; 32]), mark),
        vec![],
    ))
    .expect("one journal");
    let now = JournalsNow::new(vec![]).expect("none listed");
    CallSpan::Journals(marks.since(&now, |_| Tail::Entries(tail.clone())))
}

/// The span of a call in which the entries of `added` were added to the
/// journal `journal` after its mark: none when `added` is empty. Two calls of
/// one run must not be given the same journal for the same commit, or their
/// spans hold one entry together.
fn adding(journal: u8, added: &[&str]) -> CallSpan {
    let place = JournalPlace::new(NonZeroU64::new(3).expect("1 or more"));
    let newest = JournalEntry::new(hash_of(&"0".repeat(40)), EntryKind::Other { old: None });
    let mark = JournalMark::Kept(Position::new(place, newest.clone()));
    let mut tail = vec![newest];
    tail.extend(
        added
            .iter()
            .map(|commit| JournalEntry::new(hash_of(commit), EntryKind::Other { old: None })),
    );
    span_of(journal, mark, tail)
}

/// The span of a call whose one journal could not be read at its mark: it
/// claims nothing, and the sighting is kept (ADR-75).
fn unreadable(journal: u8) -> CallSpan {
    span_of(
        journal,
        JournalMark::NoPosition(NoPositionAtMark::Unreadable),
        vec![],
    )
}

/// What the hook after the tool call `id` of `run` keeps.
fn sighting(run: &SeenRun, id: &str, end: CallEnd, span: CallSpan) -> SightingContent {
    SightingContent::new(
        run.clone(),
        SightedCall::Identified {
            id: ToolCallId::try_from(id).expect("valid"),
            end,
            span,
        },
    )
}

/// What the hook after a tool call of `run` keeps when its input carried no id.
fn unidentified(run: &SeenRun, end: CallEnd) -> SightingContent {
    SightingContent::new(run.clone(), SightedCall::Unidentified { end })
}

// ---- one test's ledger -----------------------------------------------------------------

/// One test's directory: the ledger of [`records`], and the repository.
struct World {
    root: PathBuf,
    ledger: PathBuf,
    repo: Repo,
}

/// A document of `tokenprobe.works`: its header, its lines of works and of
/// commits, its end line, and the text written.
struct Works {
    header: Value,
    works: Vec<Value>,
    commits: Vec<Value>,
    end: Value,
}

impl Works {
    /// The line of the work `id`.
    fn work(&self, id: &str) -> &Value {
        self.works
            .iter()
            .find(|line| line["work"] == id)
            .unwrap_or_else(|| panic!("no line of the work {id}"))
    }

    /// The line of the commit `commit`.
    fn commit(&self, commit: &str) -> &Value {
        self.commits
            .iter()
            .find(|line| line["commit"] == commit)
            .unwrap_or_else(|| panic!("no line of the commit {commit}"))
    }
}

impl World {
    /// A ledger of [`records`] imported and a repository, or none where git is
    /// missing.
    fn new(name: &str, agent: Option<[usize; 2]>) -> Option<Self> {
        if !git_is_there() {
            return None;
        }
        let root = fresh_dir(name);
        let ledger = root.join("ledger");
        let records_dir = root.join("records");
        for (path, text) in records(agent) {
            let file = records_dir.join(path);
            fs::create_dir_all(file.parent().expect("a directory")).expect("the directory is made");
            fs::write(&file, text).expect("the record is written");
        }
        let repo = repository(&root);
        let world = Self { root, ledger, repo };
        let run = world.run(&["import", text_of(&records_dir)], b"");
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        Some(world)
    }

    /// Runs `tokenprobe --ledger <the ledger> <arguments>` in the directory of
    /// the test, with `input` on standard input.
    fn run(&self, arguments: &[&str], input: &[u8]) -> Run {
        use std::io::Write as _;

        let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
        command
            .current_dir(&self.root)
            .arg("--ledger")
            .arg(&self.ledger)
            .args(arguments)
            .env_remove("TOKENPROBE_LEDGER")
            .env_remove("TOKENPROBE_WORK")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("the program starts");
        child
            .stdin
            .take()
            .expect("standard input is piped")
            .write_all(input)
            .expect("the input is written");
        let output = child.wait_with_output().expect("the program ends");
        Run {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("standard output is text"),
            stderr: String::from_utf8(output.stderr).expect("standard error is text"),
        }
    }

    /// Runs a command that succeeds with `--json`, and gives its document.
    fn json(&self, arguments: &[&str]) -> Value {
        let mut all = vec!["--json"];
        all.extend_from_slice(arguments);
        let run = self.run(&all, b"");
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        assert_eq!(run.stderr, "");
        serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
    }

    /// Runs a command that is refused: exit 2, nothing on standard output, and
    /// gives standard error.
    fn refused(&self, arguments: &[&str]) -> String {
        let run = self.run(arguments, b"");
        assert_eq!(run.code, Some(2), "stdout: {}", run.stdout);
        assert_eq!(run.stdout, "");
        run.stderr
    }

    /// Runs the hook a submitted prompt runs, for `prompt`.
    fn submit(&self, prompt: &str) {
        let input = json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": SESSION,
            "prompt_id": prompt,
            "prompt": "a prompt made up for the test",
            "cwd": text_of(&self.root),
        })
        .to_string();
        let run = self.run(&["hook"], input.as_bytes());
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr, "");
    }

    /// Submits `prompt` with the work `work` open, then stops it.
    fn in_work(&self, work: &str, prompt: &str) {
        self.json(&["work", "start", work, "--session", SESSION]);
        self.submit(prompt);
        self.json(&["work", "stop", "--session", SESSION]);
    }

    /// Runs the hook before the Bash tool call `tool_use_id` of the main run,
    /// made in `prompt`: it keeps the tie and the mark, and no sighting.
    fn before_bash(&self, tool_use_id: &str, prompt: &str) {
        let input = json!({
            "hook_event_name": "PreToolUse",
            "session_id": SESSION,
            "prompt_id": prompt,
            "tool_name": "Bash",
            "tool_use_id": tool_use_id,
            "tool_input": {"command": "placeholder"},
            "cwd": text_of(&self.root),
        })
        .to_string();
        let run = self.run(&["hook"], input.as_bytes());
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert_eq!(run.stdout, "");
    }

    /// Calls the tool `tool` of tokenprobe's server with `arguments`, as the
    /// tool call `call` of the main run made in `prompt` (ADR-112): the hook
    /// before the call keeps its records, then `tokenprobe mcp` answers the
    /// call, which it does without an error.
    fn by_tool(&self, tool: &str, call: &str, prompt: &str, arguments: Value) {
        let input = json!({
            "hook_event_name": "PreToolUse",
            "session_id": SESSION,
            "prompt_id": prompt,
            "tool_name": format!("mcp__tokenprobe__{tool}"),
            "tool_use_id": call,
            "tool_input": {},
            "cwd": text_of(&self.root),
        })
        .to_string();
        let run = self.run(&["hook"], input.as_bytes());
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert_eq!(run.stdout, "");
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": tool,
                "arguments": arguments,
                "_meta": {"claudecode/toolUseId": call}
            }
        });
        let run = self.run(&["mcp"], format!("{request}\n").as_bytes());
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        let answer: Value =
            serde_json::from_str(run.stdout.trim_end()).expect("one answer of JSON-RPC");
        assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    }

    /// Keeps `contents` as the hook after a tool call keeps them.
    fn keep(&self, contents: Vec<SightingContent>) {
        let files = FileLedger::open(&self.ledger).expect("opened");
        let adapter = AdapterId::new("test-hook", "1").expect("valid");
        let clock = AtomicI64::new(1_700_000_000_000_000_000);
        for content in contents {
            let at = clock.fetch_add(1, Ordering::SeqCst);
            files
                .put_sighting(
                    &CommitSighting::new(Timestamp::from_unix_nanos(at), content),
                    &adapter,
                )
                .expect("kept");
        }
    }

    /// Writes a definition `name` of version `v`, with the member `unit`
    /// written as the JSON `unit` when given, and `estimates`: main is a yield,
    /// `dropped` a loss, any other commit pending.
    fn definition(&self, name: &str, v: u8, unit: Option<&str>, estimates: &str) -> PathBuf {
        let unit = unit.map_or_else(String::new, |unit| format!("\n  \"unit\": {unit},"));
        let path = self.root.join(format!("{name}.json"));
        fs::write(
            &path,
            format!(
                r#"{{
  "v": {v},
  "id": "test-work-states",
  "version": "1",
  "date": "2026-12-13",{unit}
  "estimates": "{estimates}",
  "rules": [
    {{ "evidence": "reachable", "condition": {{ "ref": "refs/heads/main" }}, "state": "yield" }},
    {{ "evidence": "reachable", "condition": {{ "ref": "refs/heads/dropped" }}, "state": "loss" }}
  ],
  "otherwise": "pending"
}}
"#
            ),
        )
        .expect("written");
        path
    }

    /// A definition of unit `work` with `estimates`.
    fn by_work(&self, estimates: &str) -> PathBuf {
        self.definition(&format!("work_{estimates}"), 2, Some("\"work\""), estimates)
    }

    /// `outcomes --definition <definition> --repository <the repository>`.
    fn outcomes(&self, definition: &Path) -> Value {
        self.json(&[
            "outcomes",
            "--definition",
            text_of(definition),
            "--repository",
            text_of(&self.repo.dir),
        ])
    }

    /// `outcomes` under `definition` with the rules `conventional` and
    /// `--sorted`: its header, the lines of the calls and its end line.
    fn sorted(&self, definition: &Path) -> (Value, Vec<Value>, Value) {
        let run = self.run(
            &[
                "outcomes",
                "--definition",
                text_of(definition),
                "--repository",
                text_of(&self.repo.dir),
                "--rules-template",
                "conventional",
                "--sorted",
            ],
            b"",
        );
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        let mut lines: Vec<Value> = run
            .stdout
            .lines()
            .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
            .collect();
        assert!(lines.len() >= 2, "{}", run.stdout);
        let end = lines.pop().expect("an end line");
        let entries = lines.split_off(1);
        (lines.pop().expect("a header"), entries, end)
    }

    /// `work export` with `further`, which succeeds.
    fn works(&self, further: &[&str]) -> Works {
        let mut arguments = vec!["work", "export"];
        arguments.extend_from_slice(further);
        let run = self.run(&arguments, b"");
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        let mut lines: Vec<Value> = run
            .stdout
            .lines()
            .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
            .collect();
        assert!(lines.len() >= 2, "{}", run.stdout);
        let end = lines.pop().expect("an end line");
        let header = lines.remove(0);
        assert_eq!(header["kind"], "header");
        assert_eq!(end["kind"], "end");
        let (works, commits): (Vec<Value>, Vec<Value>) =
            lines.into_iter().partition(|line| line["kind"] == "work");
        for line in &commits {
            assert_eq!(line["kind"], "commit", "{line}");
        }
        Works {
            header,
            works,
            commits,
            end,
        }
    }

    /// `work place --commit <commit>` sent by `person`, asked of the
    /// repository, saying `says` (`--work <ID>` or `--none`) with `basis` (and
    /// the method, for an estimate), which is kept; gives the files it wrote.
    fn place_commit(&self, commit: &str, says: &[&str], basis: &str) -> Vec<PathBuf> {
        let placements = self.ledger.join("work_placements");
        let before = files_under(&placements);
        let mut arguments = vec![
            "work",
            "place",
            "--writer",
            "person",
            "--repository",
            text_of(&self.repo.dir),
            "--commit",
            commit,
            "--basis",
            basis,
        ];
        arguments.extend_from_slice(says);
        if basis == "estimate" {
            arguments.extend_from_slice(&["--method", METHOD]);
        }
        let placed = self.json(&arguments);
        assert_eq!(placed["result"], "kept", "{placed}");
        assert_eq!(placed["subject"], "commit", "{placed}");
        assert_eq!(placed["session"], Value::Null, "{placed}");
        assert_eq!(placed["id"], commit, "{placed}");
        files_under(&placements)
            .into_iter()
            .filter(|file| !before.contains(file))
            .collect()
    }

    /// `work export` judged under `definition`.
    fn works_under(&self, definition: &Path) -> Works {
        self.works(&[
            "--definition",
            text_of(definition),
            "--repository",
            text_of(&self.repo.dir),
        ])
    }
}

/// The commit `commit` of a document of `outcomes`.
fn commit_of<'a>(doc: &'a Value, commit: &str) -> &'a Value {
    doc["commits"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|item| item["commit"] == commit)
        .unwrap_or_else(|| panic!("{commit} is listed: {doc}"))
}

/// The row of the work `id` of `outcomes`'s `work.works`.
fn work_row<'a>(doc: &'a Value, id: &str) -> &'a Value {
    doc["work"]["works"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|row| row["work"] == id)
        .unwrap_or_else(|| panic!("no row of the work {id}: {doc}"))
}

/// The part of the work `id` in `outcomes`.
fn part_of<'a>(doc: &'a Value, id: &str) -> &'a Value {
    &work_row(doc, id)["part"]
}

/// The part of a commit's place in the work `id`, tied by `tie`.
fn groups(id: &str, tie: &str) -> Value {
    json!({"part": "groups", "work": id, "tie": tie})
}

/// The part of a commit's place in no work, for `reason`.
fn outside_for(reason: &str) -> Value {
    json!({"part": "outside", "reason": reason})
}

/// The place `part` with what decided it (ADR-114): `by` (`makers` or
/// `placement`), `over` (the makers' reason a placement decided over, or
/// null), `beside` (what the commit's own placement says beside its makers'
/// piece of work, or null) and `breakage` (the word of its broken chain, or
/// null); without `late`, which [`without_late`] checks apart.
fn decided(part: Value, by: &str, over: Value, beside: Value, breakage: Value) -> Value {
    let mut place = part;
    place["by"] = json!(by);
    place["over"] = over;
    place["beside"] = beside;
    place["breakage"] = breakage;
    place
}

/// The place of a commit its makers put in the work `id`, tied by `tie`, with
/// no placement of its own written beside it.
fn in_work(id: &str, tie: &str) -> Value {
    let mut place = decided(
        groups(id, tie),
        "makers",
        Value::Null,
        Value::Null,
        Value::Null,
    );
    place["late"] = Value::Null;
    place
}

/// The place of a commit its makers put in no work, for `reason`, with no
/// placement of its own deciding.
fn outside(reason: &str) -> Value {
    let mut place = decided(
        outside_for(reason),
        "makers",
        Value::Null,
        Value::Null,
        Value::Null,
    );
    place["late"] = Value::Null;
    place
}

/// The place `work` of a commit with its `late` taken out, once `late` is
/// checked: null when `basis` is none, else the placement `person` sent with
/// `work place --commit`, of `basis`, with the method when an estimate, no
/// batch and no key.
fn without_late(work: &Value, basis: Option<&str>) -> Value {
    let mut work = work.clone();
    let late = work
        .as_object_mut()
        .expect("a place is an object")
        .remove("late")
        .unwrap_or_else(|| panic!("a place has `late`"));
    match basis {
        None => assert_eq!(late, Value::Null),
        Some(basis) => {
            assert_eq!(late["basis"], basis, "{late}");
            let method = if basis == "estimate" {
                json!(METHOD)
            } else {
                Value::Null
            };
            assert_eq!(late["method"], method, "{late}");
            assert_eq!(late["writer"], "person", "{late}");
            assert_eq!(late["batch"], Value::Null, "{late}");
            assert_eq!(late["key"], Value::Null, "{late}");
            assert!(late["placed_at"].is_string(), "{late}");
        }
    }
    work
}

/// `commits_by_place` with nothing a commit's own placement put in no work.
fn nothing_placed_outside() -> Value {
    json!({"placed_none": {"estimate": 0, "stated": 0, "test": 0}, "placement_broken": 0})
}

/// The tool calls of `made_by` of a commit line, in order.
fn makers(line: &Value) -> Vec<&str> {
    line["made_by"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|maker| maker["tool_call"].as_str().expect("an id"))
        .collect()
}

fn number(value: &Value) -> u64 {
    value.as_u64().unwrap_or_else(|| panic!("a count: {value}"))
}

/// The line the top of the text of `outcomes` writes after the line of
/// `estimates` when anything was passed over: where the counts are, with no
/// figure (ADR-118).
const PASSED_OVER_TOP: &str = "estimates passed over: counted on the line \
    \"passed over by estimates excluded\" below the work parts \
    (work.estimates_passed_over)";

/// The line right after `line` in `lines` starts with `next`.
fn assert_next_line_starts(lines: &[&str], line: &str, next: &str, text: &str) {
    let at = lines
        .iter()
        .position(|each| *each == line)
        .unwrap_or_else(|| panic!("{line}\n{text}"));
    assert!(
        lines
            .get(at + 1)
            .is_some_and(|after| after.starts_with(next)),
        "after {line}: {next}\n{text}"
    );
}

/// The line right after `line` in `lines` is `next`.
fn assert_next_line(lines: &[&str], line: &str, next: &str, text: &str) {
    let at = lines
        .iter()
        .position(|each| *each == line)
        .unwrap_or_else(|| panic!("{line}\n{text}"));
    assert_eq!(lines.get(at + 1).copied(), Some(next), "{text}");
}

/// Every file under `dir`, at any depth, in the order of their paths; none
/// when `dir` is not there.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(at) = dirs.pop() {
        let Ok(entries) = fs::read_dir(&at) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

// ---- the tests ---------------------------------------------------------------------------

/// ADR-111, ADR-61: the commit is in the work of the call whose span added it, not of a
/// later call that only printed its hash (`git log`); the call that printed it
/// is not among its makers, and its work, with no commit placed in it and a
/// sighting of its tool call, is `no_link`.
#[test]
fn a_commit_is_in_the_work_of_the_call_that_made_it_not_of_one_that_printed_it_later() {
    let Some(world) = World::new("made_and_printed", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    world.in_work("w-printed", PROMPTS[1]);
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![
        sighting(&run, TOOLS[0], printing(&[commit]), adding(1, &[commit])),
        sighting(&run, TOOLS[1], printing(&[commit]), adding(2, &[])),
    ]);

    let excluded = world.by_work("excluded");
    let doc = world.outcomes(&excluded);
    assert_eq!(doc["definition"]["unit"], "work");
    let judged = commit_of(&doc, commit);
    assert_eq!(judged["state"], "yield");
    assert_eq!(judged["work"], in_work("w-made", "record"));
    assert_eq!(judged["counted"], true);
    assert_eq!(part_of(&doc, "w-made"), "yield");
    assert_eq!(part_of(&doc, "w-printed"), "no_link");
    assert_eq!(doc["work"]["commits_by_place"]["groups"], 1);
    assert_eq!(doc["work"]["commits_by_place"]["outside"], json!({}));

    let works = world.works_under(&excluded);
    let line = works.commit(commit);
    assert_eq!(line["link"], "record");
    assert_eq!(line["work"], in_work("w-made", "record"));
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(line["made_by"][0]["session"], SESSION);
    assert_eq!(line["made_by"][0]["evidence"], "named_and_added");
    assert_eq!(line["counted"], true);
    assert_eq!(line["state"], "yield");
    assert_eq!(
        works.work("w-made")["commits"],
        json!({"record": 1, "estimate": 0})
    );
    assert_eq!(works.work("w-made")["outcome"], json!({"part": "yield"}));
    assert_eq!(
        works.work("w-printed")["commits"],
        json!({"record": 0, "estimate": 0})
    );
    assert_eq!(
        works.work("w-printed")["outcome"],
        json!({"part": "no_link"})
    );

    // The text says the unit and the place of the commit.
    let text = world.run(
        &[
            "outcomes",
            "--definition",
            text_of(&excluded),
            "--repository",
            text_of(&world.repo.dir),
        ],
        b"",
    );
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    assert!(
        text.stdout.lines().any(|line| line == "unit: work"),
        "{}",
        text.stdout
    );
    assert!(
        text.stdout
            .lines()
            .any(|line| line == "  in work w-made by record"),
        "{}",
        text.stdout
    );
}

/// The tool call of tokenprobe's tools that marks work inside the first prompt.
const TOOL_MARK_CALL: &str = "toolu_e1000000000000000000091";

/// ADR-111, ADR-112: the first prompt is submitted with no work open, and a
/// tool's mark made inside it starts work. The commit the prompt's Bash tool
/// call made is in that work, tied by record, through the place of the tool
/// call that made it, as the calls of the prompt are.
#[test]
fn a_commit_made_in_a_prompt_a_tools_mark_put_in_work_is_in_that_work() {
    let Some(world) = World::new("tool_mark_commit", None) else {
        return;
    };
    world.submit(PROMPTS[0]);
    world.by_tool(
        "work_start",
        TOOL_MARK_CALL,
        PROMPTS[0],
        json!({ "id": "w-tool" }),
    );
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![sighting(
        &run,
        TOOLS[0],
        printing(&[commit]),
        adding(1, &[commit]),
    )]);

    let excluded = world.by_work("excluded");
    let doc = world.outcomes(&excluded);
    let judged = commit_of(&doc, commit);
    assert_eq!(judged["work"], in_work("w-tool", "record"), "{doc}");
    assert_eq!(judged["counted"], true);
    assert_eq!(part_of(&doc, "w-tool"), "yield");
    assert_eq!(doc["work"]["commits_by_place"]["groups"], 1);
    assert_eq!(doc["work"]["commits_by_place"]["outside"], json!({}));

    let works = world.works_under(&excluded);
    let line = works.commit(commit);
    assert_eq!(line["link"], "record");
    assert_eq!(line["work"], in_work("w-tool", "record"));
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(
        works.work("w-tool")["commits"],
        json!({"record": 1, "estimate": 0})
    );
    assert_eq!(works.work("w-tool")["outcome"], json!({"part": "yield"}));
}

/// ADR-111, ADR-61 (an estimate): a failed call added the commit's entry in work A, a
/// later call of work B printed its hash. The link is an estimate, the commit
/// is in A, made by the failed call alone, and its makers do not disagree.
#[test]
fn a_commit_added_in_a_failed_call_is_in_its_work_and_a_later_print_does_not_split_it() {
    let Some(world) = World::new("failed_and_printed", None) else {
        return;
    };
    world.in_work("w-failed", PROMPTS[0]);
    world.in_work("w-printed", PROMPTS[1]);
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![
        sighting(&run, TOOLS[0], CallEnd::Failed, adding(1, &[commit])),
        sighting(&run, TOOLS[1], printing(&[commit]), adding(2, &[])),
    ]);

    let counted = world.by_work("counted");
    let works = world.works_under(&counted);
    let line = works.commit(commit);
    assert_eq!(line["link"], "estimate");
    assert_eq!(line["work"], in_work("w-failed", "record"));
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(line["made_by"][0]["evidence"], "added_in_failed_call");
    assert_eq!(line["counted"], true);

    let doc = world.outcomes(&counted);
    assert_eq!(
        commit_of(&doc, commit)["work"],
        in_work("w-failed", "record")
    );
    assert_eq!(part_of(&doc, "w-failed"), "yield");
    assert_eq!(part_of(&doc, "w-printed"), "no_link");

    // Under records only the estimate link is not counted at all: the commit
    // is not listed, and no work has it.
    let excluded = world.by_work("excluded");
    let works = world.works_under(&excluded);
    assert!(works.commits.is_empty(), "{:?}", works.commits);
    assert_eq!(
        works.work("w-failed")["outcome"],
        json!({"part": "no_link"})
    );
}

/// ADR-111: a commit is outside any work, with its reason: printed only, by an
/// identified call or by a call with no id (`maker_not_in_span`, no maker, not
/// counted in the work of the call that printed it); linked by a correction
/// (`linked_by_correction`); added by two calls of one run in two pieces of
/// work (`makers_disagree`).
#[test]
fn a_commit_no_tool_call_can_be_said_to_have_made_is_outside_with_its_reason() {
    let Some(world) = World::new("outside_reasons", None) else {
        return;
    };
    world.in_work("w-one", PROMPTS[0]);
    world.in_work("w-two", PROMPTS[1]);
    let run = run_of(None);
    let repo = &world.repo;
    world.keep(vec![
        // Two calls of one run each add an entry of `on_main`, in two journals,
        // in two pieces of work.
        sighting(
            &run,
            TOOLS[0],
            printing(&[]),
            adding(1, &[repo.on_main.as_str()]),
        ),
        // The second also prints `dropped`, which no span added.
        sighting(
            &run,
            TOOLS[1],
            printing(&[repo.dropped.as_str()]),
            adding(2, &[repo.on_main.as_str()]),
        ),
        // A call with no id prints `wip`.
        unidentified(&run, printing(&[repo.wip.as_str()])),
        // A call with no id of another run prints `also_main`: its claim lets
        // a correction reach the commit (ADR-78), and the correction below
        // names the main run, which the rule does not link it to, so the
        // correction makes the link (ADR-79). A correction naming the run the
        // rule links would only check the rule's link.
        unidentified(&run_of(Some(AGENT)), printing(&[repo.also_main.as_str()])),
    ]);
    let corrected = world.json(&[
        "correct",
        "made",
        repo.also_main.as_str(),
        "--session",
        SESSION,
    ]);
    assert_eq!(corrected["kept"], "new", "{corrected}");

    let counted = world.by_work("counted");
    let works = world.works_under(&counted);
    for (commit, reason) in [
        (repo.on_main.as_str(), "makers_disagree"),
        (repo.dropped.as_str(), "maker_not_in_span"),
        (repo.wip.as_str(), "maker_not_in_span"),
        (repo.also_main.as_str(), "linked_by_correction"),
    ] {
        let line = works.commit(commit);
        assert_eq!(line["link"], "estimate", "{commit}");
        assert_eq!(line["work"], outside(reason), "{commit}");
        assert_eq!(line["counted"], false, "{commit}");
    }
    // The makers of the commit that two calls added are both; the others have
    // none.
    assert_eq!(
        makers(works.commit(repo.on_main.as_str())),
        [TOOLS[0], TOOLS[1]]
    );
    for commit in [
        repo.dropped.as_str(),
        repo.wip.as_str(),
        repo.also_main.as_str(),
    ] {
        assert_eq!(works.commit(commit)["made_by"], json!([]), "{commit}");
    }
    assert_eq!(
        works.end["commits_by_place"],
        json!({
            "groups": {"record": 0, "estimate": 0},
            "outside": {"linked_by_correction": 1, "maker_not_in_span": 2, "makers_disagree": 1},
            "placed": nothing_placed_outside()
        })
    );

    // No commit is placed in either piece of work, and a sighting of a tool
    // call placed in each is kept.
    let doc = world.outcomes(&counted);
    assert_eq!(part_of(&doc, "w-one"), "no_link");
    assert_eq!(part_of(&doc, "w-two"), "no_link");
    assert_eq!(
        doc["work"]["commits_by_place"],
        json!({
            "groups": 0,
            "outside": {"linked_by_correction": 1, "maker_not_in_span": 2, "makers_disagree": 1},
            "placed": nothing_placed_outside()
        })
    );
    for (commit, reason) in [
        (repo.on_main.as_str(), "makers_disagree"),
        (repo.dropped.as_str(), "maker_not_in_span"),
        (repo.wip.as_str(), "maker_not_in_span"),
        (repo.also_main.as_str(), "linked_by_correction"),
    ] {
        let judged = commit_of(&doc, commit);
        assert_eq!(judged["work"], outside(reason), "{commit}");
        assert_eq!(judged["counted"], false, "{commit}");
    }
}

/// ADR-111, ADR-109: a subagent's commit is in the work of the instruction its run
/// answers, through the tool call that started the run (ADR-109), whatever the
/// order of the lines of its record; one whose tool use no record holds is
/// outside with `tool_call_not_seen`.
#[test]
fn a_subagents_commit_is_in_the_work_of_the_instruction_its_run_answers() {
    let mut placed = Vec::new();
    for (name, order) in [
        ("subagent_commit", [0, 1]),
        ("subagent_commit_reordered", [1, 0]),
    ] {
        let Some(world) = World::new(name, Some(order)) else {
            return;
        };
        world.in_work("w-started", PROMPTS[0]);
        world.in_work("w-later", PROMPTS[1]);
        let agent = run_of(Some(AGENT));
        let repo = &world.repo;
        world.keep(vec![
            sighting(
                &agent,
                AGENT_TOOL,
                printing(&[repo.on_main.as_str()]),
                adding(1, &[repo.on_main.as_str()]),
            ),
            sighting(
                &agent,
                AGENT_TOOL_NOT_SEEN,
                printing(&[repo.dropped.as_str()]),
                adding(2, &[repo.dropped.as_str()]),
            ),
        ]);

        let excluded = world.by_work("excluded");
        let works = world.works_under(&excluded);
        let made = works.commit(repo.on_main.as_str());
        assert_eq!(made["link"], "record");
        assert_eq!(made["work"], in_work("w-started", "record"));
        assert_eq!(makers(made), [AGENT_TOOL]);
        let not_seen = works.commit(repo.dropped.as_str());
        assert_eq!(not_seen["work"], outside("tool_call_not_seen"));
        assert_eq!(makers(not_seen), [AGENT_TOOL_NOT_SEEN]);
        assert_eq!(works.work("w-started")["outcome"], json!({"part": "yield"}));

        let doc = world.outcomes(&excluded);
        assert_eq!(part_of(&doc, "w-started"), "yield");
        placed.push((
            commit_of(&doc, repo.on_main.as_str())["work"].clone(),
            commit_of(&doc, repo.dropped.as_str())["work"].clone(),
        ));
    }
    assert_eq!(placed[0], placed[1]);
}

/// The ledger of a placement of basis `estimate`: the first prompt is
/// submitted in no work, and a placement of basis `estimate` puts it in
/// `w-estimated`; the Bash call of that prompt printed `on_main` and added its
/// entry in its span, a record.
fn estimate_world(name: &str) -> Option<World> {
    let world = World::new(name, None)?;
    world.submit(PROMPTS[0]);
    world.json(&["work", "declare", "w-estimated"]);
    world.json(&[
        "work",
        "place",
        "--writer",
        "person",
        "--session",
        SESSION,
        "--prompt",
        PROMPTS[0],
        "--work",
        "w-estimated",
        "--basis",
        "estimate",
        "--method",
        METHOD,
    ]);
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![sighting(
        &run,
        TOOLS[0],
        printing(&[commit]),
        adding(1, &[commit]),
    )]);
    Some(world)
}

/// A prompt put in a piece of work by a placement of basis `estimate` ties the
/// commit its call made by `estimate`, while its link is a record (ADR-111).
/// Under `excluded` the placement decides nothing: the call that made the
/// commit is read at its stamp, which put the prompt in no work, so the commit
/// is outside with that reason and not counted, and the piece of work has no
/// commit and no sighting (`not_observed`, never `unknown`). Under `counted`
/// the placement acts: the commit is in the piece of work, tied by estimate,
/// counted, and the work is in its state.
#[test]
fn a_commit_placed_by_an_estimate_counts_only_when_the_definition_counts_estimates() {
    let Some(world) = estimate_world("placed_by_estimate") else {
        return;
    };
    let commit = world.repo.on_main.as_str();

    let excluded = world.by_work("excluded");
    let doc = world.outcomes(&excluded);
    let judged = commit_of(&doc, commit);
    assert_eq!(judged["work"], outside("stamped_none"));
    assert_eq!(judged["counted"], false);
    assert_eq!(judged["state"], "yield");
    assert_eq!(part_of(&doc, "w-estimated"), "not_observed");
    // What the switch passed over is said beside (ADR-117): the commit, and
    // the calls the estimate would have put in `w-estimated`.
    let passed = &doc["work"]["estimates_passed_over"];
    assert_eq!(passed["commits"], json!({"linked": 1, "unlinked": 0}));
    let calls_passed = number(&passed["calls"]["calls"]);
    // The text says the same: one line with the counts and how to count
    // them, then the figures of the calls passed over beneath it.
    let text = world.run(
        &[
            "outcomes",
            "--definition",
            text_of(&excluded),
            "--repository",
            text_of(&world.repo.dir),
        ],
        b"",
    );
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    let lines: Vec<&str> = text.stdout.lines().collect();
    let header = format!(
        "passed over by estimates excluded: commits linked 1, with no link 0; \
         calls {calls_passed}; a definition with \"estimates\": \"counted\" counts them"
    );
    let at = lines
        .iter()
        .position(|line| *line == header)
        .unwrap_or_else(|| panic!("{header}\n{}", text.stdout));
    assert_eq!(
        lines.get(at + 1).copied(),
        Some(format!("  calls: {calls_passed}").as_str()),
        "{}",
        text.stdout
    );
    assert!(
        lines[at + 1..]
            .iter()
            .any(|line| line.starts_with("  calls without a prompt id: ")),
        "{}",
        text.stdout
    );
    // The top says it right after the switch, naming that line and the
    // member, with no figure (ADR-118).
    assert_next_line(
        &lines,
        "estimates: excluded (records only)",
        PASSED_OVER_TOP,
        &text.stdout,
    );
    let works = world.works_under(&excluded);
    assert_eq!(
        works.end["estimates_passed_over"],
        json!({"commits": {"linked": 1, "unlinked": 0}})
    );
    let line = works.commit(commit);
    assert_eq!(line["link"], "record");
    assert_eq!(line["work"], outside("stamped_none"));
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(line["counted"], false);
    assert_eq!(
        works.work("w-estimated")["commits"],
        json!({"record": 0, "estimate": 0})
    );
    assert_eq!(
        works.work("w-estimated")["outcome"],
        json!({"part": "not_observed"})
    );

    let counted = world.by_work("counted");
    let doc = world.outcomes(&counted);
    let judged = commit_of(&doc, commit);
    assert_eq!(judged["work"], in_work("w-estimated", "estimate"));
    assert_eq!(judged["counted"], true);
    assert_eq!(part_of(&doc, "w-estimated"), "yield");
    // Counted, nothing is passed over; the calls passed over under
    // `excluded` are those the estimate puts in `w-estimated` here.
    assert_eq!(doc["work"]["estimates_passed_over"], Value::Null);
    assert!(calls_passed > 0);
    assert_eq!(
        calls_passed,
        number(&work_row(&doc, "w-estimated")["estimate"]["calls"])
    );
    // Counted, the top reads as before: no line names what was passed over
    // (ADR-118).
    let text = world.run(
        &[
            "outcomes",
            "--definition",
            text_of(&counted),
            "--repository",
            text_of(&world.repo.dir),
        ],
        b"",
    );
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    let lines: Vec<&str> = text.stdout.lines().collect();
    assert_next_line_starts(&lines, "estimates: counted", "judged at: ", &text.stdout);
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("estimates passed over")),
        "{}",
        text.stdout
    );
    let works = world.works_under(&counted);
    assert_eq!(works.end["estimates_passed_over"], Value::Null);
    let line = works.commit(commit);
    assert_eq!(line["work"], in_work("w-estimated", "estimate"));
    assert_eq!(line["counted"], true);
    assert_eq!(
        works.work("w-estimated")["commits"],
        json!({"record": 0, "estimate": 1})
    );
    assert_eq!(
        works.work("w-estimated")["outcome"],
        json!({"part": "yield"})
    );
}

/// The ledger of the tests of the parts: `w-mixed` whose call made a yield and
/// a loss, `w-unreadable` whose call's sighting holds only a journal that could
/// not be read, `w-tied` whose Bash call has its tie and its mark and no
/// sighting, the fourth prompt submitted in no work, and `w-declared` with no
/// call.
fn parts_world(name: &str) -> Option<World> {
    let world = World::new(name, None)?;
    world.in_work("w-mixed", PROMPTS[0]);
    world.in_work("w-unreadable", PROMPTS[1]);
    world.in_work("w-tied", PROMPTS[2]);
    world.before_bash(TOOLS[2], PROMPTS[2]);
    world.submit(PROMPTS[3]);
    world.json(&["work", "declare", "w-declared"]);
    let run = run_of(None);
    let repo = &world.repo;
    world.keep(vec![
        sighting(
            &run,
            TOOLS[0],
            printing(&[repo.on_main.as_str(), repo.dropped.as_str()]),
            adding(1, &[repo.on_main.as_str(), repo.dropped.as_str()]),
        ),
        sighting(&run, TOOLS[1], printing(&[]), unreadable(2)),
    ]);
    Some(world)
}

/// ADR-111, ADR-96: commits in two states make `mixed`; a sighting that claims nothing,
/// of a tool call placed in the work, makes `no_link`; a Bash call with only
/// its tie and its mark, and a work with no call, are `not_observed`. None is
/// 0, a loss or `unknown`.
#[test]
fn each_piece_of_work_says_what_came_of_it_in_these_words() {
    let Some(world) = parts_world("parts") else {
        return;
    };
    let excluded = world.by_work("excluded");
    let doc = world.outcomes(&excluded);
    assert_eq!(part_of(&doc, "w-mixed"), "mixed");
    assert_eq!(part_of(&doc, "w-unreadable"), "no_link");
    assert_eq!(part_of(&doc, "w-tied"), "not_observed");

    let works = world.works_under(&excluded);
    assert_eq!(works.work("w-mixed")["outcome"], json!({"part": "mixed"}));
    assert_eq!(
        works.work("w-mixed")["commits"],
        json!({"record": 2, "estimate": 0})
    );
    assert_eq!(
        works.work("w-unreadable")["outcome"],
        json!({"part": "no_link"})
    );
    assert_eq!(
        works.work("w-tied")["outcome"],
        json!({"part": "not_observed"})
    );
    assert_eq!(
        works.work("w-declared")["outcome"],
        json!({"part": "not_observed"})
    );
    assert_eq!(
        works.work("w-declared")["commits"],
        json!({"record": 0, "estimate": 0})
    );
    assert_eq!(works.work("w-declared")["label"], Value::Null);
    for line in &works.works {
        assert_eq!(line["stated"], Value::Null, "{line}");
        assert_eq!(line["statements"], json!([]), "{line}");
    }
}

/// The lines of `outcomes --sorted` bundled by their `work_outcome`, each tie
/// apart, add up to `work.parts`; the parts add up to the totals (REQ-13,
/// ADR-110, ADR-111). Under a definition that counts estimates each piece of
/// work's ties are also those of its group of `report --by work`; under one
/// that excludes them, the place of each call is read with the placements of
/// basis `estimate` passed over, as its commits are, so they can differ. Over
/// the ledger of the parts and over one where a placement of basis `estimate`
/// puts a call and a commit in a piece of work, under either switch.
#[test]
fn the_parts_of_work_add_up_to_the_lines_the_totals_and_report_by_work() {
    let Some(world) = parts_world("parts_add_up") else {
        return;
    };
    for estimates in ["excluded", "counted"] {
        let doc = parts_add_up(&world, &world.by_work(estimates), estimates == "counted");
        // The call of the fourth prompt is in no work, and says why.
        assert_eq!(
            doc["work"]["parts"]["outside"]["stamped_none"]["calls"], 1,
            "{estimates}"
        );
    }

    let Some(world) = estimate_world("parts_add_up_estimate") else {
        return;
    };
    // Counted: the call of the first prompt is placed by the estimate, and is
    // summed in the tie `estimate` of the part of its work.
    let doc = parts_add_up(&world, &world.by_work("counted"), true);
    let row = work_row(&doc, "w-estimated");
    assert_eq!(row["part"], "yield");
    assert_eq!(row["estimate"]["calls"], 1);
    assert_eq!(row["record"]["calls"], 0);
    assert_eq!(doc["work"]["parts"]["yield"]["estimate"]["calls"], 1);
    // Excluded: the estimate decides nothing for the call either, which is
    // read at its stamp, as the commit it made is: in no work, and so not in
    // the part of `w-estimated`.
    let doc = parts_add_up(&world, &world.by_work("excluded"), false);
    assert_eq!(part_of(&doc, "w-estimated"), "not_observed");
    assert_eq!(doc["work"]["parts"]["not_observed"]["estimate"]["calls"], 0);
    assert_eq!(doc["work"]["parts"]["yield"]["estimate"]["calls"], 0);
    assert_eq!(doc["work"]["parts"]["outside"]["stamped_none"]["calls"], 1);
}

/// The ledger of a stamp under an estimate: the first prompt is submitted with
/// `w-stamped` open, and a placement of basis `estimate` puts it in
/// `w-estimated`; the Bash call of that prompt printed `on_main` and added its
/// entry in its span, a record.
fn stamped_estimate_world(name: &str) -> Option<World> {
    let world = World::new(name, None)?;
    world.in_work("w-stamped", PROMPTS[0]);
    world.json(&["work", "declare", "w-estimated"]);
    world.json(&[
        "work",
        "place",
        "--writer",
        "person",
        "--session",
        SESSION,
        "--prompt",
        PROMPTS[0],
        "--work",
        "w-estimated",
        "--basis",
        "estimate",
        "--method",
        METHOD,
    ]);
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![sighting(
        &run,
        TOOLS[0],
        printing(&[commit]),
        adding(1, &[commit]),
    )]);
    Some(world)
}

/// ADR-110, ADR-111: under `excluded`, a call whose prompt is stamped in a
/// piece of work and put in another by a placement of basis `estimate` is
/// judged at its stamp, tied by record: its line's `work_outcome` says that
/// tie, while its `work`, which every placement acts on, says the estimate's
/// piece of work and tie. The lines, each `work_outcome.tie` apart, and the
/// rows of `work.works`, each tie apart, add up to the parts. Under `counted`
/// the two agree.
#[test]
fn the_tie_of_a_line_and_of_a_row_of_work_is_the_one_the_judgement_read() {
    let Some(world) = stamped_estimate_world("tie_of_the_judgement") else {
        return;
    };
    let call_of = |entries: &[Value]| -> Value {
        entries
            .iter()
            .find(|entry| entry["request_id"] == REQUESTS[0])
            .expect("the line of the first prompt's call")
            .clone()
    };

    let excluded = world.by_work("excluded");
    let doc = parts_add_up(&world, &excluded, false);
    let (_, entries, _) = world.sorted(&excluded);
    let line = call_of(&entries);
    assert_eq!(
        line["work_outcome"],
        json!({"part": "yield", "tie": "record"})
    );
    assert_eq!(line["work"]["work"], "w-estimated");
    assert_eq!(line["work"]["tie"], "estimate");
    let row = work_row(&doc, "w-stamped");
    assert_eq!(row["part"], "yield");
    assert_eq!(row["record"]["calls"], 1);
    assert_eq!(row["estimate"]["calls"], 0);
    // `w-estimated` is a group of `report --by work`, and the judgement puts
    // no call in it.
    let row = work_row(&doc, "w-estimated");
    assert_eq!(row["part"], "not_observed");
    assert_eq!(row["record"]["calls"], 0);
    assert_eq!(row["estimate"]["calls"], 0);
    assert_eq!(doc["work"]["parts"]["yield"]["record"]["calls"], 1);
    assert_eq!(doc["work"]["parts"]["yield"]["estimate"]["calls"], 0);

    let counted = world.by_work("counted");
    let doc = parts_add_up(&world, &counted, true);
    let (_, entries, _) = world.sorted(&counted);
    let line = call_of(&entries);
    assert_eq!(
        line["work_outcome"],
        json!({"part": "yield", "tie": "estimate"})
    );
    assert_eq!(line["work"]["work"], "w-estimated");
    assert_eq!(line["work"]["tie"], "estimate");
    let row = work_row(&doc, "w-estimated");
    assert_eq!(row["part"], "yield");
    assert_eq!(row["estimate"]["calls"], 1);
    assert_eq!(row["record"]["calls"], 0);
}

/// Checks that the parts of `outcomes` under `definition` add up to its lines
/// and its totals, and, when `as_report`, that each piece of work's ties are
/// the groups of `report --by work`; gives its document.
fn parts_add_up(world: &World, definition: &Path, as_report: bool) -> Value {
    let doc = world.outcomes(definition);
    let parts = &doc["work"]["parts"];

    // The calls of each part, by the lines.
    let (header, entries, _) = world.sorted(definition);
    assert_eq!(header["definition"]["unit"], "work");
    assert!(header["conventions"]["work_outcome"].is_string());
    let mut by_lines: BTreeMap<(String, String), u64> = BTreeMap::new();
    for entry in &entries {
        let outcome = &entry["work_outcome"];
        let part = outcome["part"].as_str().expect("a part").to_owned();
        // The tie is the one the judgement read, which `work_outcome` writes,
        // not the line's `work`, which every placement acts on.
        let second = match part.as_str() {
            "outside" | "no_prompt" => {
                assert_eq!(outcome.get("tie"), None, "{entry}");
                outcome["reason"].as_str().expect("a reason").to_owned()
            }
            _ => outcome["tie"].as_str().expect("a tie").to_owned(),
        };
        *by_lines.entry((part, second)).or_default() += 1;
    }
    let mut by_parts: BTreeMap<(String, String), u64> = BTreeMap::new();
    let mut sum = 0;
    for (part, inside) in parts.as_object().expect("the parts") {
        for (second, scope) in inside.as_object().expect("a part") {
            let calls = number(&scope["calls"]);
            sum += calls;
            if calls > 0 {
                by_parts.insert((part.clone(), second.clone()), calls);
            }
        }
    }
    assert_eq!(by_lines, by_parts);
    assert_eq!(sum, number(&doc["totals"]["calls"]));
    assert_eq!(sum, u64::try_from(entries.len()).expect("a count"));

    // The rows of `work.works` of a part, each tie apart, add up to it.
    let mut by_rows: BTreeMap<(String, String), u64> = BTreeMap::new();
    for row in doc["work"]["works"].as_array().expect("a list") {
        let part = row["part"].as_str().expect("a part");
        for tie in ["record", "estimate"] {
            let calls = number(&row[tie]["calls"]);
            if calls > 0 {
                *by_rows
                    .entry((part.to_owned(), tie.to_owned()))
                    .or_default() += calls;
            }
        }
    }
    let in_work: BTreeMap<(String, String), u64> = by_parts
        .iter()
        .filter(|((part, _), _)| part != "outside" && part != "no_prompt")
        .map(|(key, calls)| (key.clone(), *calls))
        .collect();
    assert_eq!(by_rows, in_work);
    if !as_report {
        return doc;
    }

    // Each piece of work's ties, as `report --by work` sums them.
    let report = world.json(&["report", "--by", "work"]);
    let groups = report["work"]["groups"].as_array().expect("a list");
    assert!(!groups.is_empty());
    for group in groups {
        let id = group["work"].as_str().expect("an id");
        let row = work_row(&doc, id);
        for tie in ["record", "estimate"] {
            assert_eq!(row[tie]["calls"], group[tie]["calls"], "{id} {tie}");
            assert_eq!(row[tie]["tokens"], group[tie]["tokens"], "{id} {tie}");
        }
    }
    doc
}

/// ADR-111: a definition of format 2 must write its unit; one of format 1 must
/// not, and is read with the unit `run`. Under the unit `run` the members the
/// unit `work` adds are `null`, and the output is the same whichever format
/// says it; the states of the commits are the same under either unit.
#[test]
fn a_definition_declares_its_unit_and_format_1_is_read_as_the_unit_run() {
    let Some(world) = World::new("units", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    let run = run_of(None);
    let repo = &world.repo;
    world.keep(vec![sighting(
        &run,
        TOOLS[0],
        printing(&[repo.on_main.as_str(), repo.dropped.as_str()]),
        adding(1, &[repo.on_main.as_str(), repo.dropped.as_str()]),
    )]);

    // Refused: a unit left out, `null` or another word in version 2, and a
    // unit in version 1.
    for (name, v, unit) in [
        ("no_unit", 2, None),
        ("null_unit", 2, Some("null")),
        ("task_unit", 2, Some("\"task\"")),
        ("unit_in_v1", 1, Some("\"work\"")),
    ] {
        let definition = world.definition(name, v, unit, "excluded");
        let said = world.refused(&[
            "outcomes",
            "--definition",
            text_of(&definition),
            "--repository",
            text_of(&repo.dir),
        ]);
        assert!(!said.is_empty(), "{name}");
    }

    let v1 = world.definition("v1", 1, None, "excluded");
    let v2_run = world.definition("v2_run", 2, Some("\"run\""), "excluded");
    let v2_work = world.by_work("excluded");
    let first = world.outcomes(&v1);
    assert_eq!(first["definition"]["unit"], "run");
    assert_eq!(first["work"], Value::Null);
    for commit in first["commits"].as_array().expect("a list") {
        assert_eq!(commit["work"], Value::Null, "{commit}");
        assert_eq!(commit["counted"], Value::Null, "{commit}");
    }
    let (header, entries, _) = world.sorted(&v1);
    assert_eq!(header["definition"]["unit"], "run");
    for entry in &entries {
        assert_eq!(entry["work_outcome"], Value::Null, "{entry}");
    }

    // The same output whichever format says the unit `run`, but for what
    // names the file and the time it was judged at.
    let strip = |doc: &Value| {
        let mut doc = doc.clone();
        let members = doc.as_object_mut().expect("an object");
        members.remove("judged_at");
        members
            .get_mut("definition")
            .and_then(Value::as_object_mut)
            .expect("a definition")
            .remove("sha256");
        doc
    };
    let second = world.outcomes(&v2_run);
    assert_eq!(strip(&first), strip(&second));

    // The states are the same under the unit `work`.
    let by_work = world.outcomes(&v2_work);
    let states = |doc: &Value| -> BTreeMap<String, Value> {
        doc["commits"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|commit| {
                (
                    commit["commit"].as_str().expect("a hash").to_owned(),
                    commit["state"].clone(),
                )
            })
            .collect()
    };
    assert_eq!(states(&first), states(&by_work));
    assert_eq!(states(&first).len(), 2);

    // The templates of format 1 are read as before, with the unit `run`; those
    // of the unit `work` say it.
    for (template, unit) in [
        ("default-branch", "run"),
        ("tag", "run"),
        ("merged-pull-request", "run"),
        ("work-default-branch", "work"),
        ("work-tag", "work"),
        ("work-merged-pull-request", "work"),
    ] {
        let doc = world.json(&[
            "outcomes",
            "--template",
            template,
            "--repository",
            text_of(&repo.dir),
        ]);
        assert_eq!(doc["definition"]["unit"], unit, "{template}");
        assert_eq!(doc["work"].is_null(), unit == "run", "{template}");
    }
}

/// ADR-111: `work export` judges under a definition of unit `work` or under
/// none, and refuses one of unit `run` (exit code 2, nothing written), by a
/// file of format 1 or 2 or by a template: the part of a piece of work is
/// defined only under the unit `work`.
#[test]
fn work_export_refuses_a_definition_of_unit_run() {
    let Some(world) = World::new("export_unit_run", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    let v1 = world.definition("v1", 1, None, "excluded");
    let v2_run = world.definition("v2_run", 2, Some("\"run\""), "excluded");
    for definition in [&v1, &v2_run] {
        let said = world.refused(&[
            "work",
            "export",
            "--definition",
            text_of(definition),
            "--repository",
            text_of(&world.repo.dir),
        ]);
        assert!(said.contains("definition of unit run"), "{said}");
    }
    for template in ["default-branch", "tag", "merged-pull-request"] {
        let said = world.refused(&[
            "work",
            "export",
            "--template",
            template,
            "--repository",
            text_of(&world.repo.dir),
        ]);
        assert!(
            said.contains("definition of unit run"),
            "{template}: {said}"
        );
    }
    // Under the unit `work`, and without a definition, it writes.
    let works = world.works_under(&world.by_work("excluded"));
    assert_eq!(works.header["definition"]["unit"], "work");
    let works = world.works(&[]);
    assert_eq!(works.header["definition"], Value::Null);
    assert_eq!(
        works.work("w-made")["outcome"],
        json!({"part": "not_judged"})
    );
}

/// ADR-110, ADR-111: a declaration or a statement file that cannot be read
/// decides no place. The end line of `work export` counts it in
/// `work_damaged_files`, after the files of `place_damaged_files`, as
/// `work.damaged_files` of `report --by work` counts the declaration file,
/// and not in `place_damaged_files`, which names what an export names.
#[test]
fn a_damaged_declaration_or_statement_file_is_a_work_file_and_not_a_place_file() {
    let Some(world) = World::new("work_damaged_files", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    world.json(&["work", "declare", "w-declared", "--label", "later"]);
    world.json(&["work", "say", "w-made", "done"]);
    let clean = world.works(&[]);
    for member in ["place_damaged_files", "work_damaged_files"] {
        assert_eq!(
            clean.end[member],
            json!({"count": 0, "files": []}),
            "{member}"
        );
    }

    let declarations = files_under(&world.ledger.join("work_declarations"));
    assert_eq!(declarations.len(), 1, "{declarations:?}");
    fs::write(&declarations[0], "{").expect("the declaration file is damaged");
    let statements = files_under(&world.ledger.join("work_statements"));
    assert_eq!(statements.len(), 1, "{statements:?}");
    fs::write(&statements[0], "{").expect("the statement file is damaged");

    let run = world.run(&["work", "export"], b"");
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(run.stderr.contains("work_damaged_files"), "{}", run.stderr);
    let works = world.works(&[]);
    assert_eq!(
        works.end["place_damaged_files"],
        json!({"count": 0, "files": []})
    );
    assert_eq!(works.end["work_damaged_files"]["count"], 2);
    let paths: Vec<&str> = works.end["work_damaged_files"]["files"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|file| file["path"].as_str().expect("a path"))
        .collect();
    assert!(paths[0].contains("work_declarations"), "{paths:?}");
    assert!(paths[1].contains("work_statements"), "{paths:?}");
    // The statement's chain is broken; the declaration's work is not declared.
    assert_eq!(works.work("w-made")["stated"], "broken");
    assert!(works.works.iter().all(|line| line["work"] != "w-declared"));
    // `report --by work` counts the declaration file, and reads no statement.
    let run = world.run(&["--json", "report", "--by", "work"], b"");
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let report: Value = serde_json::from_str(&run.stdout).expect("one JSON document");
    assert_eq!(report["work"]["damaged_files"]["count"], 1);
}

/// `--session` is refused under a definition of unit `work`: a piece of work
/// spans sessions.
#[test]
fn a_session_is_refused_under_the_unit_work() {
    let Some(world) = World::new("session_refused", None) else {
        return;
    };
    let said = world.refused(&[
        "outcomes",
        "--template",
        "work-default-branch",
        "--repository",
        text_of(&world.repo.dir),
        "--session",
        SESSION,
    ]);
    assert!(
        said.contains("--session cannot be given with a definition of unit work"),
        "{said}"
    );
    // Under the unit `run` it is taken.
    world.json(&[
        "outcomes",
        "--template",
        "default-branch",
        "--repository",
        text_of(&world.repo.dir),
        "--session",
        SESSION,
    ]);
}

/// ADR-111: a statement is written beside the part of its work and never read into
/// it, nor into whether a commit counts.
#[test]
fn a_statement_changes_no_part_and_no_count() {
    let Some(world) = World::new("statement_apart", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    world.in_work("w-printed", PROMPTS[1]);
    let run = run_of(None);
    let repo = &world.repo;
    world.keep(vec![
        sighting(
            &run,
            TOOLS[0],
            printing(&[repo.wip.as_str()]),
            adding(1, &[repo.wip.as_str()]),
        ),
        sighting(
            &run,
            TOOLS[1],
            printing(&[repo.wip.as_str()]),
            adding(2, &[]),
        ),
    ]);
    let excluded = world.by_work("excluded");
    let before = world.outcomes(&excluded);
    let works_before = world.works_under(&excluded);

    world.json(&["work", "say", "w-made", "done"]);
    world.json(&["work", "say", "w-made", "dropped"]);
    world.json(&["work", "say", "w-printed", "done"]);

    let after = world.outcomes(&excluded);
    assert_eq!(after["work"], before["work"]);
    assert_eq!(after["commits"], before["commits"]);
    assert_eq!(part_of(&after, "w-made"), "pending");
    let works = world.works_under(&excluded);
    assert_eq!(works.commits, works_before.commits);
    for id in ["w-made", "w-printed"] {
        assert_eq!(
            works.work(id)["outcome"],
            works_before.work(id)["outcome"],
            "{id}"
        );
    }
    let made = works.work("w-made");
    assert_eq!(made["stated"]["says"], "dropped");
    let said: Vec<&Value> = made["statements"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|statement| &statement["says"])
        .collect();
    assert_eq!(said, [&json!("done"), &json!("dropped")]);
    assert_eq!(works.work("w-printed")["stated"]["says"], "done");
}

/// ADR-111, REQ-40: the ids of the pieces of work are the same in the lines, in
/// `report --by work`, in `work status` and in `tokenprobe.works`; the end of
/// the document counts its lines, and its commits by place add up to its
/// commit lines.
#[test]
fn the_document_of_works_counts_its_lines_and_names_the_work_as_every_output_does() {
    let Some(world) = parts_world("works_document") else {
        return;
    };
    world.json(&["work", "start", "w-open", "--session", SESSION]);
    let excluded = world.by_work("excluded");
    let works = world.works_under(&excluded);

    assert_eq!(works.header["v"], 1);
    assert_eq!(works.header["format"], "tokenprobe.works");
    assert_eq!(works.header["definition"]["unit"], "work");
    assert_eq!(works.header["definition"]["estimates"], "excluded");
    assert_eq!(
        number(&works.end["works"]),
        u64::try_from(works.works.len()).expect("a count")
    );
    assert_eq!(
        number(&works.end["commits"]),
        u64::try_from(works.commits.len()).expect("a count")
    );
    let by_place = &works.end["commits_by_place"];
    let placed = number(&by_place["groups"]["record"]) + number(&by_place["groups"]["estimate"]);
    let outside: u64 = by_place["outside"]
        .as_object()
        .expect("reasons")
        .values()
        .map(number)
        .sum();
    let placed_none: u64 = by_place["placed"]["placed_none"]
        .as_object()
        .expect("bases")
        .values()
        .map(number)
        .sum();
    let placed_outside = placed_none + number(&by_place["placed"]["placement_broken"]);
    assert_eq!(
        placed + outside + placed_outside,
        number(&works.end["commits"])
    );
    // The commits of each work's line add up to the commits placed.
    let of_works: u64 = works
        .works
        .iter()
        .map(|line| number(&line["commits"]["record"]) + number(&line["commits"]["estimate"]))
        .sum();
    assert_eq!(of_works, placed);

    // The same ids, under the same member name.
    let in_document: BTreeSet<&str> = works
        .works
        .iter()
        .map(|line| line["work"].as_str().expect("an id"))
        .collect();
    let report = world.json(&["report", "--by", "work"]);
    let in_report: BTreeSet<String> = report["work"]["groups"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|group| group["work"].as_str().expect("an id").to_owned())
        .collect();
    let (_, entries, _) = world.sorted(&excluded);
    let in_lines: BTreeSet<String> = entries
        .iter()
        .filter(|entry| entry["work"]["part"] == "groups")
        .map(|entry| entry["work"]["work"].as_str().expect("an id").to_owned())
        .collect();
    assert_eq!(in_lines, in_report);
    for id in &in_report {
        assert!(in_document.contains(id.as_str()), "{id}");
    }
    let doc = world.outcomes(&excluded);
    for row in doc["work"]["works"].as_array().expect("a list") {
        assert!(
            in_document.contains(row["work"].as_str().expect("an id")),
            "{row}"
        );
    }
    let status = world.json(&["work", "status", "--session", SESSION]);
    assert_eq!(status["open"]["work"], "w-open");
    assert!(in_document.contains("w-open"));
    assert_eq!(works.work("w-open")["open"], true);
    assert_eq!(works.work("w-mixed")["open"], false);
    assert_eq!(
        in_document,
        BTreeSet::from(["w-declared", "w-mixed", "w-open", "w-tied", "w-unreadable"])
    );
}

/// ADR-111, ADR-75: a ledger with no sighting and no link: `work export` and `outcomes`
/// succeed; without a definition every piece of work is `not_judged`, with one
/// `not_observed`.
#[test]
fn a_ledger_with_no_sighting_writes_every_work_unjudged_or_not_observed() {
    let Some(world) = World::new("no_sighting", None) else {
        return;
    };
    world.in_work("w-quiet", PROMPTS[0]);

    let works = world.works(&[]);
    assert_eq!(works.header["definition"], Value::Null);
    assert!(works.commits.is_empty());
    assert_eq!(
        works.work("w-quiet")["outcome"],
        json!({"part": "not_judged"})
    );
    assert_eq!(works.end["works"], 1);
    assert_eq!(works.end["commits"], 0);

    let works = world.works(&[
        "--template",
        "work-default-branch",
        "--repository",
        text_of(&world.repo.dir),
    ]);
    assert_eq!(
        works.work("w-quiet")["outcome"],
        json!({"part": "not_observed"})
    );
    assert!(works.commits.is_empty());

    let doc = world.json(&[
        "outcomes",
        "--template",
        "work-default-branch",
        "--repository",
        text_of(&world.repo.dir),
    ]);
    assert_eq!(part_of(&doc, "w-quiet"), "not_observed");
    assert_eq!(doc["work"]["commits_by_place"]["groups"], 0);
}

/// The place of a commit its own placement put in no work: `placed_none`
/// with the basis `stated`.
fn placed_none_stated() -> Value {
    json!({"part": "outside", "reason": "placed_none", "basis": "stated"})
}

/// The place of a commit whose own placements are not one chain.
fn own_placement_broken() -> Value {
    json!({"part": "outside", "reason": "placement_broken", "subject": "commit"})
}

/// ADR-114, ADR-110: a commit no link places is placed by its own work
/// placement. The ledger holds the transcripts alone, with no sighting (issue
/// #153, Acceptance 1): a commit stated in a piece of work gives it the
/// commit's state, never `not_observed`. Its line has no link, no run and no
/// maker, `by` is `placement` and `over` null, and `late` is the placement
/// sent. Under `excluded` a commit an estimate alone places has no line; under
/// `counted` it is in the work by the tie `estimate`. A commit placed in none
/// is in none with `placed_none` and its basis, counted under `placed` apart
/// from the makers' reasons, and its state is counted in `placed_states` at
/// the top, apart from `states`, and in `judged.placed`. Without a definition
/// nothing is judged and every
/// placement acts; a withdraw leaves no line.
#[test]
fn a_commit_with_no_link_is_placed_by_its_own_work_placement() {
    let Some(world) = World::new("commit_no_link", None) else {
        return;
    };
    world.json(&["work", "declare", "w-stated"]);
    world.json(&["work", "declare", "w-estimated"]);
    let repo = &world.repo;
    world.place_commit(&repo.on_main, &["--work", "w-stated"], "stated");
    world.place_commit(&repo.dropped, &["--work", "w-estimated"], "estimate");
    world.place_commit(&repo.wip, &["--none"], "stated");
    let by_placement =
        |part: Value| decided(part, "placement", Value::Null, Value::Null, Value::Null);
    let placed_by_stated = json!({
        "groups": {"record": 1, "estimate": 0},
        "outside": {},
        "placed": {"placed_none": {"estimate": 0, "stated": 1, "test": 0}, "placement_broken": 0}
    });

    let excluded = world.by_work("excluded");
    let works = world.works_under(&excluded);
    assert_eq!(works.commits.len(), 2, "{:?}", works.commits);
    let line = works.commit(&repo.on_main);
    assert_eq!(line["link"], Value::Null);
    assert_eq!(line["made_by"], json!([]));
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        by_placement(groups("w-stated", "record"))
    );
    assert_eq!(line["counted"], true);
    assert_eq!(line["state"], "yield");
    let line = works.commit(&repo.wip);
    assert_eq!(line["link"], Value::Null);
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        by_placement(placed_none_stated())
    );
    assert_eq!(line["counted"], false);
    assert_eq!(line["state"], "pending");
    let stated = works.work("w-stated");
    assert_eq!(stated["commits"], json!({"record": 1, "estimate": 0}));
    assert_eq!(
        stated["commits_by"],
        json!({"makers": 0, "placement": {"estimate": 0, "stated": 1, "test": 0}})
    );
    assert_eq!(stated["outcome"], json!({"part": "yield"}));
    assert_eq!(
        works.work("w-estimated")["outcome"],
        json!({"part": "not_observed"})
    );
    assert_eq!(works.end["commits_by_place"], placed_by_stated);
    // The commit an estimate alone places has no line, and is counted as
    // passed over (ADR-117).
    assert_eq!(
        works.end["estimates_passed_over"],
        json!({"commits": {"linked": 0, "unlinked": 1}})
    );

    let doc = world.outcomes(&excluded);
    let passed = &doc["work"]["estimates_passed_over"];
    assert_eq!(passed["commits"], json!({"linked": 0, "unlinked": 1}));
    assert_eq!(passed["calls"]["calls"], 0);
    let judged = commit_of(&doc, &repo.on_main);
    assert_eq!(judged["run"], Value::Null);
    assert_eq!(judged["link"], Value::Null);
    assert_eq!(
        without_late(&judged["work"], Some("stated")),
        by_placement(groups("w-stated", "record"))
    );
    assert_eq!(judged["counted"], true);
    assert_eq!(
        without_late(&commit_of(&doc, &repo.wip)["work"], Some("stated")),
        by_placement(placed_none_stated())
    );
    assert_eq!(part_of(&doc, "w-stated"), "yield");
    // Under `excluded` the estimate places nothing, and the piece of work it
    // named has no call, no group and no commit: it has no row.
    assert!(
        doc["work"]["works"]
            .as_array()
            .expect("a list")
            .iter()
            .all(|row| row["work"] != "w-estimated"),
        "{doc}"
    );
    let mut placed = placed_by_stated.clone();
    placed["groups"] = json!(1);
    assert_eq!(doc["work"]["commits_by_place"], placed);
    // The commits with no link are counted by state apart from the linked
    // ones, of which there are none (ADR-73, REQ-11), at the top beside them:
    // a reader of the top alone reads that commits were judged.
    assert_eq!(doc["judged"], json!({"linked": 0, "placed": 2}));
    assert_eq!(
        doc["placed_states"],
        json!({"yield": 1, "loss": 0, "pending": 1, "unknown": 0})
    );
    assert_eq!(doc["placed_unknown_reasons"], json!({}));
    assert_eq!(
        doc["states"],
        json!({"yield": 0, "loss": 0, "pending": 0, "unknown": 0})
    );
    assert!(doc["work"].get("placed_states").is_none(), "{doc}");

    // The text says the same.
    let text = world.run(
        &[
            "outcomes",
            "--definition",
            text_of(&excluded),
            "--repository",
            text_of(&repo.dir),
        ],
        b"",
    );
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    let lines: Vec<&str> = text.stdout.lines().collect();
    for expected in [
        format!("commit {}: yield, with no link", repo.on_main),
        "  in work w-stated by record, placed by its work placement".to_owned(),
        "commits judged: 0 linked, 2 placed with no link".to_owned(),
        "yield (placed with no link): 1".to_owned(),
        "pending (placed with no link): 1".to_owned(),
        "unknown by reason (placed with no link): none".to_owned(),
        "commits placed in a piece of work: 1; in none: by its own work placement: \
         placed_none (stated) 1"
            .to_owned(),
        "passed over by estimates excluded: commits linked 0, with no link 1; calls 0; \
         a definition with \"estimates\": \"counted\" counts them"
            .to_owned(),
    ] {
        assert!(
            lines.contains(&expected.as_str()),
            "{expected}\n{}",
            text.stdout
        );
    }
    assert_next_line(
        &lines,
        "estimates: excluded (records only)",
        PASSED_OVER_TOP,
        &text.stdout,
    );

    let counted = world.by_work("counted");
    let works = world.works_under(&counted);
    assert_eq!(works.end["estimates_passed_over"], Value::Null);
    assert_eq!(works.commits.len(), 3, "{:?}", works.commits);
    let line = works.commit(&repo.dropped);
    assert_eq!(
        without_late(&line["work"], Some("estimate")),
        by_placement(groups("w-estimated", "estimate"))
    );
    assert_eq!(line["state"], "loss");
    let estimated = works.work("w-estimated");
    assert_eq!(estimated["commits"], json!({"record": 0, "estimate": 1}));
    assert_eq!(
        estimated["commits_by"],
        json!({"makers": 0, "placement": {"estimate": 1, "stated": 0, "test": 0}})
    );
    assert_eq!(estimated["outcome"], json!({"part": "loss"}));

    // Without a definition nothing is judged, and every placement acts.
    let works = world.works(&[]);
    assert_eq!(works.end["estimates_passed_over"], Value::Null);
    let line = works.commit(&repo.on_main);
    assert_eq!(line["link"], Value::Null);
    assert_eq!(line["counted"], Value::Null);
    assert_eq!(line["state"], "not_judged");
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        by_placement(groups("w-stated", "record"))
    );
    assert_eq!(
        without_late(&works.commit(&repo.dropped)["work"], Some("estimate")),
        by_placement(groups("w-estimated", "estimate"))
    );
    assert_eq!(
        works.work("w-stated")["outcome"],
        json!({"part": "not_judged"})
    );

    // A withdraw: no placement holds, and the commit has no line.
    world.place_commit(&repo.wip, &["--withdraw"], "stated");
    let works = world.works(&[]);
    assert!(
        works
            .commits
            .iter()
            .all(|line| line["commit"] != repo.wip.as_str()),
        "{:?}",
        works.commits
    );
}

/// The top of `outcomes` says how many commits were judged, linked and placed
/// with no link, the two never added: each judged commit is in exactly one of
/// `states` and `placed_states`, which add up to `judged.linked` and
/// `judged.placed`. Under the unit `run` no placement is read, and the placed
/// members are null, not 0 (REQ-31); under the unit `work` with nothing placed
/// they are 0 and `{}`.
#[test]
fn the_top_of_outcomes_says_how_many_commits_were_judged_linked_and_placed_never_added() {
    let Some(world) = World::new("judged_top", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    let run = run_of(None);
    let linked = world.repo.on_main.as_str();
    world.keep(vec![sighting(
        &run,
        TOOLS[0],
        printing(&[linked]),
        adding(1, &[linked]),
    )]);
    let excluded = world.by_work("excluded");
    let by_run = world.definition("judged_run", 2, Some("\"run\""), "excluded");
    let text_under = |definition: &Path| {
        let text = world.run(
            &[
                "outcomes",
                "--definition",
                text_of(definition),
                "--repository",
                text_of(&world.repo.dir),
            ],
            b"",
        );
        assert_eq!(text.code, Some(0), "{}", text.stderr);
        text.stdout
    };
    let state_sum = |states: &Value| -> u64 {
        states
            .as_object()
            .expect("a map of states")
            .values()
            .map(number)
            .sum()
    };

    // Under the unit `work`, with nothing placed: read, and none.
    let doc = world.outcomes(&excluded);
    assert_eq!(doc["judged"], json!({"linked": 1, "placed": 0}));
    assert_eq!(
        doc["placed_states"],
        json!({"yield": 0, "loss": 0, "pending": 0, "unknown": 0})
    );
    assert_eq!(doc["placed_unknown_reasons"], json!({}));
    // No estimate in the ledger: nothing passed over, every member written
    // at 0, and no line of it in the text (ADR-117).
    assert_eq!(
        doc["work"]["estimates_passed_over"]["commits"],
        json!({"linked": 0, "unlinked": 0})
    );
    assert_eq!(doc["work"]["estimates_passed_over"]["calls"]["calls"], 0);
    let text = text_under(&excluded);
    assert!(!text.contains("passed over"), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    // Nothing passed over, the top reads as before (ADR-117, ADR-118).
    assert_next_line_starts(
        &lines,
        "estimates: excluded (records only)",
        "judged at: ",
        &text,
    );
    for expected in [
        "commits judged: 1 linked, 0 placed with no link",
        "yield (placed with no link): 0",
        "unknown by reason (placed with no link): none",
    ] {
        assert!(lines.contains(&expected), "{expected}\n{text}");
    }

    // Under the unit `run`: no placement is read, so the placed members are
    // null and the text says the linked commits alone.
    let doc = world.outcomes(&by_run);
    assert_eq!(doc["judged"], json!({"linked": 1, "placed": null}));
    assert_eq!(doc["placed_states"], Value::Null);
    assert_eq!(doc["placed_unknown_reasons"], Value::Null);
    assert_eq!(doc["work"], Value::Null);
    assert_eq!(state_sum(&doc["states"]), 1);
    let text = text_under(&by_run);
    assert!(
        text.lines().any(|line| line == "commits judged: 1 linked"),
        "{text}"
    );
    assert!(!text.contains("placed with no link"), "{text}");
    // Under the unit `run` no placement is read, so nothing is passed over
    // and the top reads as before (ADR-118).
    let lines: Vec<&str> = text.lines().collect();
    assert_next_line_starts(
        &lines,
        "estimates: excluded (records only)",
        "judged at: ",
        &text,
    );

    // Under the unit `work`, one linked commit and two placed with no link:
    // one in a piece of work, one in none.
    world.json(&["work", "declare", "w-placed"]);
    world.place_commit(&world.repo.also_main, &["--work", "w-placed"], "stated");
    world.place_commit(&world.repo.wip, &["--none"], "stated");
    let doc = world.outcomes(&excluded);
    assert_eq!(doc["judged"], json!({"linked": 1, "placed": 2}));
    let judged = doc["judged"].as_object().expect("an object");
    assert_eq!(
        judged.keys().map(String::as_str).collect::<Vec<_>>(),
        ["linked", "placed"],
        "{doc}"
    );
    assert_eq!(state_sum(&doc["states"]), 1);
    assert_eq!(state_sum(&doc["placed_states"]), 2);
    assert_eq!(
        doc["placed_states"],
        json!({"yield": 1, "loss": 0, "pending": 1, "unknown": 0})
    );
    assert_eq!(doc["commits"].as_array().expect("a list").len(), 3);
    assert!(doc["work"].get("placed_states").is_none(), "{doc}");
    // The text says the linked and the placed apart, and no line adds them.
    let text = text_under(&excluded);
    let judged_lines: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("commits judged:"))
        .collect();
    assert_eq!(
        judged_lines,
        ["commits judged: 1 linked, 2 placed with no link"],
        "{text}"
    );
}

/// ADR-114, ADR-111: a linked commit's own work placement. Where its makers
/// put it in a piece of work it stays there, by `makers`, and `beside` says
/// whether its own last placement agrees, differs (another piece of work, or
/// none) or is broken, with the word of the chain. Where its makers put it in
/// none (`maker_not_in_span`), its own placement decides, by `placement` over
/// the makers' reason: a piece of work, `placed_none` with its basis, or
/// `placement_broken` of the subject `commit`; those two are counted under
/// `placed`, never with the makers' reasons under `outside`. A placement file
/// of a commit a sighting claims that cannot be read breaks its chain where
/// the commits are judged, and without a definition too.
#[test]
fn a_linked_commits_own_placement_is_told_beside_its_makers_work_and_decides_where_they_give_none()
{
    let Some(world) = World::new("commit_linked_placed", None) else {
        return;
    };
    world.in_work("w-1", PROMPTS[0]);
    world.in_work("w-2", PROMPTS[1]);
    let run = run_of(None);
    let made = world.repo.on_main.clone();
    let printed = world.repo.dropped.clone();
    world.keep(vec![
        sighting(
            &run,
            TOOLS[0],
            printing(&[made.as_str()]),
            adding(1, &[made.as_str()]),
        ),
        // Printed only: no maker in its span.
        sighting(
            &run,
            TOOLS[1],
            printing(&[printed.as_str()]),
            adding(2, &[]),
        ),
    ]);
    let counted = world.by_work("counted");
    let over = json!({"reason": "maker_not_in_span"});

    // No placement of their own: their makers decide.
    let works = world.works_under(&counted);
    assert_eq!(works.commit(&made)["work"], in_work("w-1", "record"));
    assert_eq!(works.commit(&printed)["work"], outside("maker_not_in_span"));
    assert_eq!(
        works.end["commits_by_place"]["outside"],
        json!({"maker_not_in_span": 1})
    );
    assert_eq!(
        works.end["commits_by_place"]["placed"],
        nothing_placed_outside()
    );

    // The makers' piece of work again: it agrees and decides nothing. Where
    // the makers give none, the placement decides, over their reason.
    let mut made_files = world.place_commit(&made, &["--work", "w-1"], "stated");
    let mut printed_files = world.place_commit(&printed, &["--work", "w-2"], "stated");
    let works = world.works_under(&counted);
    let line = works.commit(&made);
    assert_eq!(line["link"], "record");
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        decided(
            groups("w-1", "record"),
            "makers",
            Value::Null,
            json!("agrees"),
            Value::Null
        )
    );
    let line = works.commit(&printed);
    assert_eq!(line["link"], "estimate");
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        decided(
            groups("w-2", "record"),
            "placement",
            over.clone(),
            Value::Null,
            Value::Null
        )
    );
    assert_eq!(line["counted"], true);
    assert_eq!(
        works.work("w-1")["commits_by"],
        json!({"makers": 1, "placement": {"estimate": 0, "stated": 0, "test": 0}})
    );
    assert_eq!(
        works.work("w-2")["commits_by"],
        json!({"makers": 0, "placement": {"estimate": 0, "stated": 1, "test": 0}})
    );
    let doc = world.outcomes(&counted);
    assert_eq!(part_of(&doc, "w-1"), "yield");
    assert_eq!(part_of(&doc, "w-2"), "loss");
    assert_eq!(
        without_late(&commit_of(&doc, &printed)["work"], Some("stated")),
        decided(
            groups("w-2", "record"),
            "placement",
            over.clone(),
            Value::Null,
            Value::Null
        )
    );

    // Another piece of work, then none: the makers' piece of work stays and
    // `beside` says it differs; the commit the makers gave none is in none by
    // its own placement, counted under `placed`.
    made_files.extend(world.place_commit(&made, &["--work", "w-2"], "stated"));
    made_files.extend(world.place_commit(&made, &["--none"], "stated"));
    printed_files.extend(world.place_commit(&printed, &["--none"], "stated"));
    let works = world.works_under(&counted);
    assert_eq!(
        without_late(&works.commit(&made)["work"], Some("stated")),
        decided(
            groups("w-1", "record"),
            "makers",
            Value::Null,
            json!("differs"),
            Value::Null
        )
    );
    let line = works.commit(&printed);
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        decided(
            placed_none_stated(),
            "placement",
            over.clone(),
            Value::Null,
            Value::Null
        )
    );
    assert_eq!(line["counted"], false);
    let placed_none = json!({
        "outside": {},
        "placed": {"placed_none": {"estimate": 0, "stated": 1, "test": 0}, "placement_broken": 0}
    });
    let mut expected = placed_none.clone();
    expected["groups"] = json!({"record": 1, "estimate": 0});
    assert_eq!(works.end["commits_by_place"], expected);
    let doc = world.outcomes(&counted);
    let mut expected = placed_none;
    expected["groups"] = json!(1);
    assert_eq!(doc["work"]["commits_by_place"], expected);

    // A placement file of each that cannot be read: the chain of each is
    // broken. The makers' piece of work stays, `beside` says broken with the
    // word of the chain, and no placement is written; the other is in none
    // with `placement_broken` of the subject `commit`.
    assert!(!made_files.is_empty() && !printed_files.is_empty());
    fs::write(&made_files[0], "{").expect("a placement file is damaged");
    fs::write(&printed_files[0], "{").expect("a placement file is damaged");
    let works = world.works_under(&counted);
    assert_eq!(
        without_late(&works.commit(&made)["work"], None),
        decided(
            groups("w-1", "record"),
            "makers",
            Value::Null,
            json!("broken"),
            json!("unread")
        )
    );
    assert_eq!(
        without_late(&works.commit(&printed)["work"], None),
        decided(
            own_placement_broken(),
            "placement",
            over,
            Value::Null,
            Value::Null
        )
    );
    assert_eq!(
        works.end["commits_by_place"]["placed"],
        json!({"placed_none": {"estimate": 0, "stated": 0, "test": 0}, "placement_broken": 1})
    );
    assert_eq!(works.end["commits_by_place"]["outside"], json!({}));
    assert_eq!(works.end["place_damaged_files"]["count"], 2);

    // Without a definition the links are records only: the commit printed
    // has no counted link, and its own broken chain puts it in none.
    let works = world.works(&[]);
    let line = works.commit(&printed);
    assert_eq!(line["link"], Value::Null);
    assert_eq!(line["state"], "not_judged");
    assert_eq!(
        without_late(&line["work"], None),
        decided(
            own_placement_broken(),
            "placement",
            Value::Null,
            Value::Null,
            Value::Null
        )
    );
}

/// ADR-114, ADR-111: the switch of estimates decides which side decides. The
/// makers' prompt is put in `w-estimated` by an estimate alone, and the commit
/// is stated in `w-stated`: under `counted` its makers place it, and its own
/// placement differs beside them; under `excluded` its makers are outside
/// (`stamped_none`) and its own placement decides over that reason. A
/// commit's own estimate, under `excluded`, holds nothing: its makers decide.
#[test]
fn the_switch_of_estimates_decides_whether_the_makers_or_the_commits_own_placement_place_it() {
    let Some(world) = estimate_world("commit_placed_switch") else {
        return;
    };
    world.json(&["work", "declare", "w-stated"]);
    let commit = world.repo.on_main.clone();
    world.place_commit(&commit, &["--work", "w-stated"], "stated");

    let counted = world.by_work("counted");
    let works = world.works_under(&counted);
    assert_eq!(
        without_late(&works.commit(&commit)["work"], Some("stated")),
        decided(
            groups("w-estimated", "estimate"),
            "makers",
            Value::Null,
            json!("differs"),
            Value::Null
        )
    );
    let excluded = world.by_work("excluded");
    let works = world.works_under(&excluded);
    assert_eq!(
        without_late(&works.commit(&commit)["work"], Some("stated")),
        decided(
            groups("w-stated", "record"),
            "placement",
            json!({"reason": "stamped_none"}),
            Value::Null,
            Value::Null
        )
    );
    assert_eq!(works.work("w-stated")["outcome"], json!({"part": "yield"}));

    let Some(world) = estimate_world("commit_placed_switch_estimate") else {
        return;
    };
    world.json(&["work", "declare", "w-stated"]);
    let commit = world.repo.on_main.clone();
    world.place_commit(&commit, &["--work", "w-stated"], "estimate");
    let works = world.works_under(&world.by_work("excluded"));
    assert_eq!(works.commit(&commit)["work"], outside("stamped_none"));
}

/// ADR-117: under `excluded`, a linked commit an estimate would have placed
/// and a commit with no link an estimate alone places are counted apart,
/// never added into one figure, beside the judgement: the commit with no link
/// stays on no line, and no other member of `outcomes` moves for the
/// placement that adds it.
#[test]
fn the_commits_passed_over_are_counted_linked_and_with_no_link_apart_and_move_nothing() {
    let Some(world) = estimate_world("passed_over_apart") else {
        return;
    };
    let excluded = world.by_work("excluded");
    // Everything but the time of the judgement and what was passed over.
    let rest = |doc: &Value| {
        let mut doc = doc.clone();
        let top = doc.as_object_mut().expect("an object");
        top.remove("judged_at");
        top.get_mut("work")
            .and_then(Value::as_object_mut)
            .expect("the section work")
            .remove("estimates_passed_over");
        doc
    };
    let before = world.outcomes(&excluded);
    assert_eq!(
        before["work"]["estimates_passed_over"]["commits"],
        json!({"linked": 1, "unlinked": 0})
    );

    let unlinked = world.repo.also_main.clone();
    world.place_commit(&unlinked, &["--work", "w-estimated"], "estimate");
    let doc = world.outcomes(&excluded);
    let passed = &doc["work"]["estimates_passed_over"];
    // The members as a set: no member adds the two counts into one (R4).
    let mut members = passed
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    members.sort_unstable();
    assert_eq!(members, ["calls", "commits"], "{passed}");
    assert_eq!(passed["commits"], json!({"linked": 1, "unlinked": 1}));
    assert_eq!(rest(&doc), rest(&before));
    assert!(
        doc["commits"]
            .as_array()
            .expect("a list")
            .iter()
            .all(|line| line["commit"] != unlinked.as_str()),
        "{doc}"
    );
    let works = world.works_under(&excluded);
    assert_eq!(
        works.end["estimates_passed_over"],
        json!({"commits": {"linked": 1, "unlinked": 1}})
    );
}
