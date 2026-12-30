//! `scripts/migrate-ledger.py`, from a ledger of the first release to the rows of this one.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const SCRIPT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/migrate-ledger.py"
);

/// A directory of one test, holding an old ledger and the place of the new one.
struct Shelf {
    old: PathBuf,
    new: PathBuf,
}

impl Shelf {
    /// An old ledger with its marker and nothing else.
    fn of(test: &str) -> Shelf {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("migrate-{test}"));
        let _ = std::fs::remove_dir_all(&root);
        let old = root.join("old");
        write(&old.join("ledger.json"), &json!({ "v": 1 }));
        let new = root.join("made").join("ledger.jsonl");
        Shelf { old, new }
    }

    /// A call, of the main run or of a subagent of this name.
    fn fact(&self, request: &str, session: &str, agent: Option<&str>) {
        let run = match agent {
            None => json!({ "kind": "main" }),
            Some(_) => json!({ "kind": "agent", "id": "agent_a", "parent": { "kind": "main" } }),
        };
        let attributes = match agent {
            None => json!({}),
            Some(name) => json!({ "claude_code.agent_name": { "text": name } }),
        };
        let absent = json!({ "absent": "not_carried" });
        let document = json!({
            "v": 1,
            "id": "018f0000-0000-7000-8000-000000000001",
            "received_at": 1_700_000_000_000_000_000_i64,
            "adapter": { "name": "claude-code-events", "version": "1.0.0" },
            "fact": {
                "key": { "path": "event", "request_id": request },
                "session_id": session,
                "run": run,
                "prompt_id": absent,
                "occurred_at": { "present": 1_700_000_000_000_000_000_i64 },
                "cache_write_split": absent,
                "reported_cost": absent,
                "model": "claude-sonnet",
                "tokens": { "input": 1, "output": 2, "cache_read": 3, "cache_write": 4 },
                "attributes": attributes,
            },
        });
        let file = format!("facts/v1/event/aa/{request}.json");
        write(&self.old.join(file), &document);
    }

    /// A label that follows the label of the key `before`, or none; returns its own key.
    fn label(&self, name: &str, before: Option<&str>, word: &str, made_at: i64) -> String {
        let follows = match before {
            None => json!("first"),
            Some(key) => json!({ "after": key }),
        };
        let document = json!({
            "v": 1,
            "adapter": { "name": "tokenprobe-label", "version": "1.0.0" },
            "made_at": made_at,
            "label": { "session_id": "sess", "follows": follows, "text": word },
        });
        write(
            &self.old.join(format!("labels/v1/aa/{name}.json")),
            &document,
        );
        let named = format!("label\nsess\n{}", before.unwrap_or("first"));
        let digest = Sha256::digest(named.as_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn migrate(&self) -> Output {
        Command::new("python3")
            .arg("-I")
            .arg(SCRIPT)
            .arg(&self.old)
            .arg(&self.new)
            .output()
            .unwrap()
    }

    fn migrated(&self) -> String {
        let out = self.migrate();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn stopped(&self) -> String {
        let out = self.migrate();
        assert!(!out.status.success(), "the script did not stop");
        assert!(!self.new.exists(), "a new ledger was written");
        String::from_utf8(out.stderr).unwrap()
    }

    fn tokenprobe(&self, command: &str) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
            // The settings of whoever runs the test limit nothing here.
            .env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"))
            .env("HOME", env!("CARGO_TARGET_TMPDIR"))
            .arg("--ledger")
            .arg(&self.new)
            .arg(command)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    /// The rows of calls, after `report` found every line of the ledger readable.
    fn calls(&self, count: usize) -> Vec<Value> {
        let report = self.tokenprobe("report");
        assert!(report.contains(&format!("\ncalls: {count}\n")), "{report}");
        assert!(
            report.contains("lines of the ledger that cannot be read: 0"),
            "{report}"
        );
        let rows: Vec<Value> = self
            .tokenprobe("rows")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .filter(|line: &Value| line["row"] == "call")
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }
}

fn write(path: &Path, document: &Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, document.to_string()).unwrap();
}

fn tags(row: &Value) -> Vec<&str> {
    let tags = row["tags"].as_array().unwrap().iter();
    tags.map(|tag| tag["tag"].as_str().unwrap()).collect()
}

#[test]
fn a_value_the_new_ledger_cannot_hold_is_left_out_and_counted() {
    let shelf = Shelf::of("long");
    shelf.fact("req_long", "sess", Some(&"a".repeat(300)));
    shelf.fact("req_main", "sess", None);
    shelf.fact("req_blank", " ", None);
    write(&shelf.old.join("corrections/v1/aa/one.json"), &json!({}));

    let said = shelf.migrated();
    for line in [
        "records of calls: 2\n",
        "subagent names left out: 1\n",
        "records of calls left out, for their session id: 1\n",
        "corrections of commits, not carried over: 1\n",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let rows = shelf.calls(2);
    assert!(rows.iter().any(|row| row["call"] == "req_long"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&shelf.new), 0o600);
        assert_eq!(mode(shelf.new.parent().unwrap()), 0o700);
    }
}

#[test]
fn the_last_label_is_the_end_of_the_chain_whatever_the_clock_said() {
    let shelf = Shelf::of("clock");
    shelf.fact("req_main", "sess", None);
    let first = shelf.label("one", None, "fix", 200);
    shelf.label("two", Some(&first), "review", 100);

    let said = shelf.migrated();
    assert!(said.contains("labels of sessions: 1\n"), "{said}");
    assert_eq!(tags(&shelf.calls(1)[0]), ["#review"]);
}

#[test]
fn labels_that_branch_stop_the_migration() {
    let shelf = Shelf::of("branch");
    shelf.fact("req_main", "sess", None);
    shelf.label("one", None, "fix", 1);
    shelf.label("two", None, "review", 2);

    let said = shelf.stopped();
    assert!(said.contains("follow the same one"), "{said}");
}

#[test]
fn a_directory_without_facts_is_not_a_ledger_to_migrate() {
    let shelf = Shelf::of("no-facts");

    let said = shelf.stopped();
    assert!(said.contains("facts/v1"), "{said}");
}
