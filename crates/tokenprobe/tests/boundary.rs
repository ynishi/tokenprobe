//! What each part may know: the words of a provider are in its adapter alone, the rest of the
//! program names a module of an adapter where it is listed and nowhere else, the store and each
//! adapter name the core and themselves, an adapter also what the adapters share and what reads the
//! forms of the wire, these two name neither each other nor an agent, the list of the agents hands
//! on nothing of an adapter, and the crates depend on one another in one direction.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use tokenprobe::adapters::Hooked;
use tokenprobe::adapters::shared::hook::{Happened, Input};
use tokenprobe_core::domain::words::{AgentId, PromptId, SessionId};

/// The directories of the adapters, in `src/adapters`.
const CLAUDE: &[&str] = &["claude_code"];
const CODEX: &[&str] = &["codex"];
const BOTH: &[&str] = &["claude_code", "codex"];
const ANTIGRAVITY: &[&str] = &["antigravity"];

/// Words an agent writes or reads, as they stand in the code of its adapter, each with the adapters
/// it is of. The list is kept by hand and not made from the constants of the adapters, so that it is a
/// check of its own: a word taken out of an adapter would else be looked for no more, and here the
/// test fails.
const WORDS: [(&str, &[&str]); 37] = [
    ("git_operation", CLAUDE),
    ("tool_use_result", CLAUDE),
    ("git_branch", CLAUDE),
    ("attribution_skill", CLAUDE),
    ("claudecode/toolUseId", CLAUDE),
    ("toolUseId", CLAUDE),
    ("tool_use_id", BOTH),
    ("query_source", CLAUDE),
    ("hook_event_name", BOTH),
    ("CLAUDE_CODE_ENABLE_TELEMETRY", CLAUDE),
    // Quoted, to tell the value from the word in a text or the name of a field.
    ("\"custom\"", CLAUDE),
    ("\"anthropic\"", CLAUDE),
    ("\"agent.name\"", CLAUDE),
    ("\"/v1/hooks/claude-code\"", CLAUDE),
    // The purposes of the calls it writes no record of.
    ("generate_session_title", CLAUDE),
    ("agent_summary", CLAUDE),
    ("\"compact\"", CLAUDE),
    ("token_usage_record", CODEX),
    ("session_meta", CODEX),
    ("turn_attribution", CODEX),
    ("parent_turn_id", CODEX),
    ("cached_input_tokens", CODEX),
    ("SubAgentActivity", CODEX),
    ("x-codex-turn-metadata", CODEX),
    ("\"codex\"", CODEX),
    ("\"/v1/hooks/codex\"", CODEX),
    ("approval_mode", CODEX),
    ("antigravity.trajectory_id", ANTIGRAVITY),
    ("antigravity.execution_id", ANTIGRAVITY),
    ("antigravity.google/conversation_id", ANTIGRAVITY),
    ("antigravity-client", ANTIGRAVITY),
    ("\"antigravity\"", ANTIGRAVITY),
    ("ANTIGRAVITY_OTEL_ENABLED", ANTIGRAVITY),
    ("API_PROVIDER_GOOGLE_GEMINI", ANTIGRAVITY),
    ("\"/v1/hooks/antigravity\"", ANTIGRAVITY),
    ("rootConversationId", ANTIGRAVITY),
    ("invoke_subagent", ANTIGRAVITY),
];

/// The first four as the records have them. The code of the adapter names its fields otherwise, so
/// they are looked for outside of it alone: what reads a record without its types would hold them.
const AS_WRITTEN: [&str; 4] = [
    "gitOperation",
    "toolUseResult",
    "gitBranch",
    "attributionSkill",
];

const PROVIDED: &str = "../tokenprobe-core/rsfx/domain/provided.rsfx";
/// Made from the rsfx files.
const MADE: &str = "../tokenprobe-core/src/lib.rs";

/// Where else a word stands, and there alone.
const ELSEWHERE: [(&str, &[&str]); 3] = [
    // The provided rules compare the purpose of a call with these, as a rule of a user does.
    ("generate_session_title", &[PROVIDED, MADE]),
    ("agent_summary", &[PROVIDED, MADE]),
    // And tests of the last two need a purpose whose calls have no record.
    (
        "\"compact\"",
        &[
            PROVIDED,
            MADE,
            "../tokenprobe-core/rsfx/domain/rules.rsfx",
            "src/view/tests.rs",
        ],
    ),
];

/// The modules of each adapter that what is outside of the adapters names, each with the files and
/// directories of `src` that do. A module that is not listed is asked through `Agent`.
type Named = [(&'static str, &'static [&'static str])];
const NAMED: [(&str, &Named); 3] = [
    ("claude_code", &[("settings", &["setup/"])]),
    ("codex", &[("settings", &["setup/"])]),
    ("antigravity", &[("settings", &["setup/"])]),
];

/// Which crates of this repository each may depend on.
const MAY: [(&str, &[&str]); 2] = [
    ("tokenprobe-core", &[]),
    ("tokenprobe", &["tokenprobe-core"]),
];

/// The parts of the program that know no other part of it, by their directories.
const ALONE: [&str; 6] = [
    "store",
    "adapters/antigravity",
    "adapters/claude_code",
    "adapters/codex",
    "adapters/shared",
    "adapters/wire",
];

/// Those of them that are of no agent: what the adapters share, and what reads the forms more than
/// one of them reads. Every adapter may name them, and they name no agent and not each other, so
/// `NAMED` has no entry of them.
const OF_NO_AGENT: [&str; 2] = ["shared", "wire"];

/// What the names of the agents have in them, as those of their modules and as a user is shown them.
const AGENTS: [&str; 6] = [
    "claude",
    "Claude",
    "codex",
    "Codex",
    "antigravity",
    "Antigravity",
];

fn sources(below: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(below).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// Whether the code of a file holds the word: a line of a comment does not count.
fn codes(file: &Path, word: &str) -> bool {
    let text = std::fs::read_to_string(file).unwrap();
    let mut code = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"));
    code.any(|line| line.contains(word))
}

#[test]
fn the_words_of_a_provider_are_in_its_adapter_alone() {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for below in [
        "src",
        "migrations",
        "../tokenprobe-core/src",
        "../tokenprobe-core/rsfx",
    ] {
        sources(&own.join(below), &mut files);
    }
    let adapter = |name: &str| own.join("src/adapters").join(name);
    let listed = |word: &str| {
        let found = ELSEWHERE.iter().find(|(listed, _)| *listed == word);
        found.map_or(&[][..], |(_, at)| *at)
    };
    let mut naming = Vec::new();
    for file in &files {
        // In a comment too.
        let text = std::fs::read_to_string(file).unwrap();
        let is_of = |of: &[&str]| of.iter().any(|name| file.starts_with(adapter(name)));
        // Those the records have, and the code of the adapter names otherwise.
        let as_written = AS_WRITTEN.map(|word| (word, CLAUDE));
        for (word, of) in WORDS.into_iter().chain(as_written) {
            let may = listed(word).iter().any(|at| *file == own.join(at));
            let is_inside = if AS_WRITTEN.contains(&word) {
                is_of(CLAUDE)
            } else {
                is_of(of)
            };
            if !is_inside && !may && text.contains(word) {
                naming.push((word, file));
            }
        }
    }
    assert!(naming.is_empty(), "{naming:?}");
    // Each word looked for is one each of its adapters has, and each file listed for a word still has
    // it.
    for (word, of) in WORDS {
        for name in of {
            let has = files
                .iter()
                .any(|file| file.starts_with(adapter(name)) && codes(file, word));
            assert!(has, "{name}: {word}");
        }
    }
    for (word, at) in ELSEWHERE {
        assert!(WORDS.iter().any(|(listed, _)| *listed == word), "{word}");
        for at in at {
            let text = std::fs::read_to_string(own.join(at)).unwrap();
            assert!(text.contains(word), "{word} is not in {at}");
        }
    }
}

fn of_a_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[test]
fn a_module_of_an_adapter_is_named_where_it_is_listed_alone() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    let adapters = src.join("adapters");
    let mut naming = Vec::new();
    for file in files.iter().filter(|file| !file.starts_with(&adapters)) {
        let text = std::fs::read_to_string(file).unwrap();
        for (adapter, named) in NAMED {
            for (at, _) in text.match_indices(adapter) {
                let before = text[..at].chars().next_back();
                let after = &text[at + adapter.len()..];
                // A part of a longer name, such as that of a directory of fixtures.
                // Nor is the directory of the user that a document writes as `.name`.
                let is_directory = text[..at].ends_with("`.");
                // Nor the value of `--for`, or the path of the hooks of a place.
                let is_named_to_a_user = ["--for ", "/v1/hooks/"]
                    .iter()
                    .any(|of| text[..at].ends_with(of));
                if before.is_some_and(of_a_name)
                    || after.starts_with(of_a_name)
                    || is_directory
                    || is_named_to_a_user
                {
                    continue;
                }
                // None for the adapter taken in without a module, in a group or under another name.
                let module = after.strip_prefix("::").unwrap_or_default();
                let module = module.split(|c| !of_a_name(c)).next().unwrap_or_default();
                let is_listed = named.iter().any(|(named, by)| {
                    *named == module && by.iter().any(|by| file.starts_with(src.join(by)))
                });
                if !is_listed {
                    let line = text[at..].lines().next().unwrap_or_default();
                    naming.push(format!("{}: {line}", file.display()));
                }
            }
        }
    }
    assert!(naming.is_empty(), "{naming:#?}");
}

/// One is changed, or added beside the others, without a look at the rest of the program.
#[test]
fn the_store_and_each_adapter_name_no_other_part_of_the_program() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let adapters = std::fs::read_dir(src.join("adapters")).unwrap();
    let adapters = adapters.filter(|entry| entry.as_ref().unwrap().file_name() != "mod.rs");
    assert_eq!(adapters.count(), ALONE.len() - 1, "one is not in ALONE");
    // The store is no adapter, nor is what is of no agent.
    let agents = ALONE.len() - 1 - OF_NO_AGENT.len();
    assert_eq!(NAMED.len(), agents, "one is not in NAMED");
    let of_no_agent = OF_NO_AGENT.map(|name| format!("crate::adapters::{name}::"));
    for part in ALONE {
        let itself = format!("crate::{}", part.replace('/', "::"));
        let may_share = part
            .strip_prefix("adapters/")
            .is_some_and(|name| !OF_NO_AGENT.contains(&name));
        let mut files = Vec::new();
        sources(&src.join(part), &mut files);
        assert!(!files.is_empty());
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            // A way up by two can lead out of the part, and is not told from one that does not.
            assert!(!text.contains("super::super"), "{}", file.display());
            for (at, _) in text.match_indices("crate::") {
                let named = &text[at..];
                let line = named.lines().next().unwrap();
                let is_shared =
                    may_share && of_no_agent.iter().any(|of| named.starts_with(of.as_str()));
                assert!(
                    named.starts_with(&itself) || is_shared,
                    "{}: {line}",
                    file.display()
                );
            }
        }
    }
}

/// In a comment too: what is said there of one agent is likely to hold for that one alone.
#[test]
fn what_is_of_no_agent_holds_no_name_and_no_word_of_one() {
    let adapters = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/adapters");
    let words = WORDS.map(|(word, _)| word);
    let mut holding = Vec::new();
    for part in OF_NO_AGENT {
        let mut files = Vec::new();
        sources(&adapters.join(part), &mut files);
        assert!(!files.is_empty());
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let all = AGENTS.into_iter().chain(words).chain(AS_WRITTEN);
            for word in all.filter(|word| text.contains(word)) {
                holding.push(format!("{}: {word}", file.display()));
            }
        }
    }
    assert!(holding.is_empty(), "{holding:#?}");
}

/// What is handed on by the list is named as its own, and the test of who names an adapter does not
/// see it. A module can be taken into the list by a short name, so nothing at all is handed on.
#[test]
fn the_list_of_the_agents_hands_on_nothing() {
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/adapters/mod.rs");
    let text = std::fs::read_to_string(list).unwrap();
    let code = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"));
    let code = code.collect::<Vec<_>>().join("\n");
    for statement in code.split(';') {
        let Some((before, _)) = statement.split_once("use ") else {
            continue;
        };
        if !before.is_empty() && !before.ends_with(char::is_whitespace) {
            continue;
        }
        // What stands before `use` in its own item: `pub`, `pub(crate)`, `pub(in …)` or none.
        let own = before.rsplit(['{', '}']).next().unwrap_or(before);
        let is_handed_on = own.split_whitespace().any(|word| word.starts_with("pub"));
        assert!(!is_handed_on, "{statement}");
    }
}

/// Not by their words alone: what the hooks of the three give for a message, and where a subagent
/// begins, are values of the one type the agents share.
#[test]
fn the_hooks_of_every_agent_give_the_values_they_share() {
    let heard = |agent: Hooked, input: Value| {
        let heard = agent.heard(&input.to_string()).unwrap();
        heard.event.expect("an event")
    };
    let of = |prompt: Option<&str>, happened| Input {
        session: SessionId::new("s1").ok(),
        prompt: prompt.map(|id| PromptId::new(id).unwrap()),
        happened,
        unused: Vec::new(),
    };
    let child = AgentId::new("a1").unwrap();
    // The one hook of the Antigravity CLI that says either, in the conversation of the run.
    let before_a_call = |own: &str| {
        json!({ "hookEventName": "PreInvocation", "conversationId": own,
            "rootConversationId": "s1", "invocationNum": 0, "initialNumSteps": 0,
            "cwd": "/srv/demo" })
    };

    let message = json!({ "hook_event_name": "UserPromptSubmit", "session_id": "s1",
        "prompt_id": "p1", "turn_id": "p1" });
    for agent in [Hooked::ClaudeCode, Hooked::Codex] {
        let expected = of(Some("p1"), Happened::Prompt);
        assert_eq!(heard(agent, message.clone()), expected, "{agent:?}");
    }
    assert_eq!(
        heard(Hooked::Antigravity, before_a_call("s1")),
        of(None, Happened::Prompt)
    );

    let start = json!({ "hook_event_name": "SubagentStart", "session_id": "s1",
        "prompt_id": "p1", "turn_id": "t2", "agent_id": "a1" });
    let started = Happened::SubagentStart {
        agent: Some(child.clone()),
    };
    assert_eq!(
        heard(Hooked::ClaudeCode, start.clone()),
        of(Some("p1"), started.clone())
    );
    // The turn of a subagent of Codex is its own, and no prompt.
    assert_eq!(heard(Hooked::Codex, start), of(None, started));
    assert_eq!(
        heard(Hooked::Antigravity, before_a_call("a1")),
        of(None, Happened::SubagentGo { agent: child })
    );
}

#[test]
fn the_crates_depend_on_one_another_in_one_direction() {
    let out = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let metadata: Value = serde_json::from_slice(&out.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    let name = |of: &Value| of["name"].as_str().unwrap().to_string();
    let own: BTreeSet<String> = packages.iter().map(name).collect();
    // Of every kind: a test of a crate knows no more than the crate.
    let depends = packages.iter().map(|package| {
        let on = package["dependencies"].as_array().unwrap().iter().map(name);
        (name(package), on.filter(|on| own.contains(on)).collect())
    });
    let depends: BTreeMap<String, BTreeSet<String>> = depends.collect();
    let may = MAY.map(|(name, on)| {
        let on = on.iter().map(|on| (*on).to_string());
        (name.to_string(), on.collect())
    });
    assert_eq!(depends, BTreeMap::from(may));
}
