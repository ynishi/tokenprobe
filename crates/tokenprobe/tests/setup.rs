//! `setup install` and `setup uninstall` on settings of a test, with a `claude` of the test. The
//! settings of the user are never reached: every run is given its own directory for them, its own
//! home and its own `PATH`.
#![cfg(unix)]

use std::fs;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

/// Writes down what it is asked, and keeps the server where Claude Code does. It adds none when the
/// name is taken and removes none that is not there. With a file `refuses` beside it, it adds none;
/// with `elsewhere`, it says it did and does not; with `meddles`, it puts that in the place of the
/// settings when it adds one.
const CLAUDE: &str = r#"#!/bin/sh
here=$(dirname "$0")
directory=${CLAUDE_CONFIG_DIR:-$HOME}
file="$directory/.claude.json"
echo "$*" >> "$here/asked"
there() { grep -q '"tokenprobe"' "$file" 2>/dev/null; }
refuse() { echo refused >&2; exit 1; }
case "$2" in
  add)
    if test -f "$here/refuses" || there; then refuse; fi
    if test -f "$here/elsewhere"; then exit; fi
    shift 6
    command=$1
    shift
    args=
    for word in "$@"; do args="$args${args:+, }\"$word\""; done
    printf '{"mcpServers": {"tokenprobe": {"type": "stdio", "command": "%s", "args": [%s]}}}\n' \
      "$command" "$args" > "$file"
    if test -f "$here/meddles"; then cat "$here/meddles" > "$directory/settings.json"; fi ;;
  remove)
    there || refuse
    echo '{"mcpServers": {}}' > "$file" ;;
esac
"#;

/// Settings of a user who has things set.
const BEFORE: &str = r#"{
  "model": "some-model",
  "env": {
    "OTHER": "kept"
  },
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "notify-me"
          }
        ]
      }
    ]
  },
  "permissions": {
    "allow": []
  }
}
"#;

struct Place {
    root: PathBuf,
}

impl Place {
    fn new(test: &str) -> Place {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("setup_{test}"));
        let _ = fs::remove_dir_all(&root);
        for name in ["config", "home", "bin"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        let place = Place { root };
        // Written by another process: a file this one holds open for writing cannot be run.
        let written = Command::new("/bin/sh")
            .args([
                "-c",
                r#"printf %s "$1" > "$2" && chmod 755 "$2""#,
                "sh",
                CLAUDE,
            ])
            .arg(place.root.join("bin/claude"))
            .status()
            .unwrap();
        assert!(written.success());
        place
    }

    fn settings(&self) -> PathBuf {
        self.root.join("config/settings.json")
    }

    fn record(&self) -> PathBuf {
        self.root.join("config/tokenprobe-installed.json")
    }

    fn text(&self) -> String {
        fs::read_to_string(self.settings()).unwrap()
    }

    fn value(&self) -> Value {
        serde_json::from_str(&self.text()).unwrap()
    }

    fn asked(&self) -> String {
        fs::read_to_string(self.root.join("bin/asked")).unwrap_or_default()
    }

    /// Has the `claude` of the test do as a file of this name beside it says.
    fn tell_claude(&self, name: &str, text: &str) {
        fs::write(self.root.join("bin").join(name), text).unwrap();
    }

    /// The file Claude Code keeps its MCP servers in.
    fn servers(&self) -> PathBuf {
        self.root.join("config/.claude.json")
    }

    /// Has Claude Code hold this under the name of the MCP server.
    fn register(&self, server: Value) {
        let text = json!({ "mcpServers": { "tokenprobe": server } }).to_string();
        fs::write(self.servers(), text).unwrap();
    }

    /// The command of the MCP server Claude Code has, a word each; none when it has none.
    fn registered(&self) -> Vec<String> {
        let text = fs::read_to_string(self.servers()).unwrap_or("{}".to_string());
        let held: Value = serde_json::from_str(&text).unwrap();
        let server = &held["mcpServers"]["tokenprobe"];
        let args = server["args"].as_array().into_iter().flatten();
        let words = server.get("command").into_iter().chain(args);
        words
            .map(|word| word.as_str().unwrap().to_string())
            .collect()
    }

    /// The command of the MCP server for a ledger of the test.
    fn server_of(&self, program: &str, ledger: &str) -> Vec<String> {
        let ledger = self.root.join(ledger).to_str().unwrap().to_string();
        [program, "--ledger", &ledger, "mcp"]
            .map(String::from)
            .to_vec()
    }

    /// The copies of the settings beside them.
    fn copies(&self) -> Vec<PathBuf> {
        let entries = fs::read_dir(self.root.join("config")).unwrap();
        entries
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.to_str().unwrap().contains(".before-tokenprobe-"))
            .collect()
    }

    fn path(&self) -> String {
        format!("{}:/usr/bin:/bin", self.root.join("bin").display())
    }

    fn run_with(&self, ledger: &str, path: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
            .arg("--ledger")
            .arg(self.root.join(ledger))
            .args(args)
            .env("CLAUDE_CONFIG_DIR", self.root.join("config"))
            .env("HOME", self.root.join("home"))
            .env("PATH", path)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_with("ledger.jsonl", &self.path(), args)
    }

    /// What a run that has to fail says on standard output and on standard error.
    fn refused(&self, args: &[&str]) -> (String, String) {
        let out = self.run(args);
        assert!(!out.status.success(), "{args:?}: {out:?}");
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (text(out.stdout), text(out.stderr))
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
}

/// What the hooks of an event hold in this member, of those that have it.
fn held(settings: &Value, event: &str, member: &str) -> Vec<String> {
    let groups = settings["hooks"][event].as_array().into_iter().flatten();
    groups
        .flat_map(|group| group["hooks"].as_array().unwrap())
        .filter_map(|hook| hook.get(member))
        .map(|text| text.as_str().unwrap().to_string())
        .collect()
}

/// The commands of the hooks of an event.
fn commands(settings: &Value, event: &str) -> Vec<String> {
    held(settings, event, "command")
}

/// The addresses the hooks of an event send to.
fn urls(settings: &Value, event: &str) -> Vec<String> {
    held(settings, event, "url")
}

/// The events of the hooks that run a command.
const EVENTS: [&str; 4] = ["UserPromptSubmit", "SubagentStart", "Stop", "PostToolUse"];
/// The events of the hooks that send to `listen`.
const SENDING: [&str; 3] = ["PreToolUse", "Stop", "SubagentStop"];

/// The address the hooks of a place are sent to.
fn address(port: u16) -> String {
    format!("http://127.0.0.1:{port}/v1/hooks/claude-code")
}
const PROGRAM: &str = env!("CARGO_BIN_EXE_tokenprobe");
const INSTALL: [&str; 3] = ["setup", "install", "--yes"];
const UNINSTALL: [&str; 3] = ["setup", "uninstall", "--yes"];

#[test]
fn what_is_installed_is_taken_out_and_the_rest_stays() {
    let place = Place::new("round");
    fs::write(place.settings(), BEFORE).unwrap();
    place.ok(&["setup", "install", "--yes"]);
    let set = place.value();
    assert_eq!(set["model"], "some-model");
    assert_eq!(set["env"]["OTHER"], "kept");
    assert_eq!(set["env"]["OTEL_LOGS_EXPORTER"], "otlp");
    assert_eq!(commands(&set, "Stop")[0], "notify-me");
    for event in SENDING {
        assert_eq!(urls(&set, event), [address(4318)], "{event}");
    }
    assert!(place.asked().contains("mcp add --scope user tokenprobe --"));
    assert!(place.record().is_file());

    let (text, asked) = (place.text(), place.asked());
    let said = place.ok(&["setup", "install", "--yes"]);
    assert!(said.contains("nothing to change"), "{said}");
    assert_eq!(place.text(), text);
    assert_eq!(place.asked().matches("mcp add").count(), 1, "{asked}");

    place.ok(&["setup", "uninstall", "--yes"]);
    assert_eq!(place.text(), BEFORE);
    assert!(place.asked().contains("mcp remove --scope user tokenprobe"));
    assert!(!place.record().exists());
}

/// An object on one line need not be on one line again.
#[test]
fn settings_on_one_line_have_their_values_and_order_again() {
    let place = Place::new("line");
    let before = r#"{"model": "m", "env": {"B": "b", "A": "a"}, "other": true}"#;
    fs::write(place.settings(), before).unwrap();
    place.ok(&["setup", "install", "--yes"]);
    place.ok(&["setup", "uninstall", "--yes"]);
    // No value here holds a space, so the text without them is the values in their order.
    let packed = |text: &str| text.split_whitespace().collect::<String>();
    assert_eq!(packed(&place.text()), packed(before));
}

#[test]
fn a_variable_that_was_there_before_stays() {
    let place = Place::new("held");
    let before = "{\n  \"env\": {\n    \"OTEL_LOGS_EXPORTER\": \"otlp\"\n  }\n}\n";
    fs::write(place.settings(), before).unwrap();
    place.ok(&["setup", "install", "--yes"]);
    place.ok(&["setup", "uninstall", "--yes"]);
    assert_eq!(place.value()["env"]["OTEL_LOGS_EXPORTER"], "otlp");
}

#[test]
fn another_ledger_and_port_take_the_place_of_those_before() {
    let place = Place::new("again");
    place.ok(&["setup", "install", "--yes"]);
    let args = ["setup", "--port", "4999", "install", "--yes"];
    let out = place.run_with("other.jsonl", &place.path(), &args);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        place.registered(),
        place.server_of(PROGRAM, "other.jsonl"),
        "the MCP server is replaced too"
    );
    let set = place.value();
    let endpoint = &set["env"]["OTEL_EXPORTER_OTLP_ENDPOINT"];
    assert_eq!(endpoint, "http://127.0.0.1:4999");
    for event in EVENTS {
        let commands = commands(&set, event);
        assert_eq!(commands.len(), 1, "{event}");
        assert!(commands[0].contains("other.jsonl"), "{commands:?}");
    }
    for event in SENDING {
        assert_eq!(urls(&set, event), [address(4999)], "{event}");
    }

    place.ok(&["setup", "uninstall", "--yes"]);
    let left = place.value();
    assert_eq!(left, json!({}));
    assert!(place.registered().is_empty());
}

/// The rules of what may be used without asking.
fn allowed(settings: &Value) -> Vec<String> {
    let rules = settings["permissions"]["allow"].as_array();
    let rules = rules.into_iter().flatten();
    rules
        .map(|rule| rule.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_label_may_be_given_without_asking_until_it_is_taken_out() {
    let place = Place::new("allowed");
    let before = json!({ "permissions": { "allow": ["Bash(ls:*)"], "deny": ["WebFetch"] } });
    fs::write(place.settings(), before.to_string()).unwrap();
    place.ok(&INSTALL);
    let ledger = place.root.join("ledger.jsonl");
    let command = format!("Bash({PROGRAM} --ledger {} label:*)", ledger.display());
    let all = ["Bash(ls:*)", "mcp__tokenprobe__label", &command];
    assert_eq!(allowed(&place.value()), all);

    let said = place.ok(&INSTALL);
    assert!(said.contains("nothing to change"), "{said}");
    assert_eq!(allowed(&place.value()), all);

    // That of another ledger takes the place of the one before, and the others stay.
    let out = place.run_with("other.jsonl", &place.path(), &INSTALL);
    assert!(out.status.success(), "{out:?}");
    let of_other = command.replace("ledger.jsonl", "other.jsonl");
    let rules = allowed(&place.value());
    assert_eq!(rules.len(), 3, "{rules:?}");
    assert!(rules.contains(&of_other), "{rules:?}");

    place.ok(&UNINSTALL);
    assert_eq!(place.value(), before);
}

#[test]
fn a_permission_that_was_there_before_stays() {
    let place = Place::new("allowed_before");
    let before = json!({ "permissions": { "allow": ["mcp__tokenprobe__label"] } });
    fs::write(place.settings(), before.to_string()).unwrap();
    let said = place.ok(&INSTALL);
    assert!(
        said.contains("permission mcp__tokenprobe__label: there"),
        "{said}"
    );
    assert_eq!(allowed(&place.value()).len(), 2);
    place.ok(&UNINSTALL);
    assert_eq!(place.value(), before);
}

/// Takes out of the settings and of the record what a version that sends nothing to `listen` did not
/// put in.
fn without_sending(settings: &mut Value, record: &mut Value) {
    let hooks = settings["hooks"].as_object_mut().unwrap();
    for groups in hooks.values_mut() {
        let groups = groups.as_array_mut().unwrap();
        groups.retain(|group| group["hooks"][0]["type"] != "http");
    }
    hooks.retain(|_, groups| !groups.as_array().unwrap().is_empty());
    record.as_object_mut().unwrap().remove("http");
}

/// The record of what was installed.
fn recorded(place: &Place) -> Value {
    serde_json::from_str(&fs::read_to_string(place.record()).unwrap()).unwrap()
}

#[test]
fn an_install_of_a_version_that_sends_nothing_gets_the_hooks_that_send() {
    let place = Place::new("upgraded");
    fs::write(place.settings(), BEFORE).unwrap();
    place.ok(&INSTALL);
    let wanted = place.value();
    let (mut settings, mut record) = (wanted.clone(), recorded(&place));
    without_sending(&mut settings, &mut record);
    fs::write(place.settings(), settings.to_string()).unwrap();
    fs::write(place.record(), record.to_string()).unwrap();

    let said = place.ok(&INSTALL);
    for line in [
        "hook PreToolUse: add",
        "hook Stop: there",
        "hook Stop: add",
        "hook SubagentStop: add",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    assert_eq!(place.value(), wanted);
    place.ok(&UNINSTALL);
    let before: Value = serde_json::from_str(BEFORE).unwrap();
    assert_eq!(place.value(), before);
}

#[test]
fn a_hook_of_another_program_that_sends_stays() {
    let place = Place::new("sent_elsewhere");
    let other = "http://127.0.0.1:4318/other";
    let far = "http://example.com:4318/v1/hooks/claude-code";
    let sent = |url: &str| json!({ "hooks": [{ "type": "http", "url": url }] });
    let before = json!({ "hooks": { "PreToolUse": [sent(other)], "Stop": [sent(far)] } });
    let before = before.to_string();
    let parsed: Value = serde_json::from_str(&before).unwrap();
    fs::write(place.settings(), &before).unwrap();
    place.ok(&INSTALL);
    assert_eq!(urls(&place.value(), "PreToolUse"), [other, &address(4318)]);
    assert_eq!(urls(&place.value(), "Stop"), [far, &address(4318)]);
    place.ok(&UNINSTALL);
    assert_eq!(place.value(), parsed);

    place.ok(&INSTALL);
    fs::remove_file(place.record()).unwrap();
    place.ok(&UNINSTALL);
    assert_eq!(urls(&place.value(), "PreToolUse"), [other]);
    assert_eq!(urls(&place.value(), "Stop"), [far]);
    assert!(urls(&place.value(), "SubagentStop").is_empty());
}

/// What the version before put in: no permission, hooks that name no port, none that sends, and a
/// record that knows of none of these.
#[test]
fn what_an_earlier_version_put_in_is_gone_on_from() {
    let place = Place::new("earlier");
    fs::write(place.settings(), BEFORE).unwrap();
    place.ok(&INSTALL);
    let wanted = place.value();

    let of_earlier = |text: String| text.replace(" hook --port 4318 ||", " hook ||");
    let (mut settings, mut record) = (wanted.clone(), recorded(&place));
    without_sending(&mut settings, &mut record);
    settings["permissions"]["allow"] = json!([]);
    let settings = of_earlier(settings.to_string());
    record.as_object_mut().unwrap().remove("permissions");
    let record = of_earlier(record.to_string());
    assert!(!settings.contains("--port") && !record.contains("--port"));
    fs::write(place.settings(), settings).unwrap();
    fs::write(place.record(), record).unwrap();

    let said = place.ok(&INSTALL);
    for line in [
        "env OTEL_LOGS_EXPORTER=otlp: there",
        "permission mcp__tokenprobe__label: add",
        "hook Stop: replace ",
        "hook PreToolUse: add",
        "MCP server tokenprobe: there",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    assert_eq!(place.value(), wanted);
    assert_eq!(place.asked().matches("mcp add").count(), 1);
    place.ok(&UNINSTALL);
    let before: Value = serde_json::from_str(BEFORE).unwrap();
    assert_eq!(place.value(), before);
}

/// A `listen` that is stopped when the test is done with it.
struct Listening(std::process::Child);

impl Drop for Listening {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn an_install_says_when_no_one_receives_the_events_and_nothing_of_it_when_one_does() {
    let place = Place::new("listened");
    let free = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = free.local_addr().unwrap().port().to_string();
    drop(free);
    let said = place.ok(&["setup", "--port", &port, "install", "--yes"]);
    let start = format!("ledger.jsonl listen --port {port}\n");
    assert!(said.contains("`listen` does not answer"), "{said}");
    assert!(said.ends_with(&start), "{said}");

    let mut child = Command::new(PROGRAM)
        .arg("--ledger")
        .arg(place.root.join("ledger.jsonl"))
        .args(["listen", "--port", "0"])
        // The session records of whoever runs the test are not read.
        .env("CLAUDE_CONFIG_DIR", place.root.join("config"))
        .env("HOME", place.root.join("home"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let _listening = Listening(child);
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    let port = line.trim().rsplit(':').next().unwrap();
    let said = place.ok(&["setup", "--port", port, "install", "--yes"]);
    assert!(said.trim_end().ends_with("from its next start."), "{said}");
}

#[test]
fn what_is_refused_leaves_the_settings() {
    let place = Place::new("refused");
    let refused = |text: &str, path: &str| {
        fs::write(place.settings(), text).unwrap();
        let out = place.run_with("ledger.jsonl", path, &["setup", "install", "--yes"]);
        assert!(!out.status.success(), "{out:?}");
        assert_eq!(place.text(), text);
        assert!(!place.record().exists());
    };
    let path = place.path();
    for text in [
        "{ not json",
        "[]",
        r#"{"env": {"OTEL_LOGS_EXPORTER": "console"}}"#,
        r#"{"env": []}"#,
        r#"{"hooks": []}"#,
        r#"{"hooks": {"Stop": {}}}"#,
        r#"{"hooks": {"Stop": [{"command": "notify-me"}]}}"#,
        r#"{"env": {}, "model": "m", "env": {}}"#,
        r#"{"env": {"A": "a", "A": "b"}}"#,
        r#"{"hooks": {"Stop": [], "Stop": []}}"#,
        r#"{"permissions": []}"#,
        r#"{"permissions": {"allow": "Bash(ls:*)"}}"#,
    ] {
        refused(text, &path);
    }
    assert!(place.asked().is_empty(), "{}", place.asked());
    refused(BEFORE, &place.root.join("home").display().to_string());
    place.tell_claude("refuses", "");
    refused(BEFORE, &path);
}

#[test]
fn without_yes_and_without_a_terminal_nothing_is_changed() {
    let place = Place::new("unasked");
    fs::write(place.settings(), BEFORE).unwrap();
    let (shown, _) = place.refused(&["setup", "install"]);
    assert_eq!(place.text(), BEFORE);
    assert!(place.asked().is_empty());

    // All of what would change was shown.
    place.ok(&INSTALL);
    let set = place.value();
    for (name, value) in set["env"].as_object().unwrap() {
        let line = format!("env {name}={}: add", value.as_str().unwrap());
        assert!(name == "OTHER" || shown.contains(&line), "{line}: {shown}");
    }
    for event in EVENTS {
        let command = commands(&set, event).pop().unwrap();
        assert!(shown.contains(&format!("hook {event}")), "{shown}");
        assert!(shown.contains(&command), "{command}: {shown}");
    }
    for event in SENDING {
        let url = urls(&set, event).pop().unwrap();
        assert!(shown.contains(&format!("hook {event}")), "{shown}");
        assert!(shown.contains(&url), "{url}: {shown}");
    }
    let rules = allowed(&set);
    assert_eq!(rules.len(), 2, "{rules:?}");
    for rule in rules {
        let line = format!("permission {rule}: add");
        assert!(shown.contains(&line), "{line}: {shown}");
    }
    let asked = format!("claude {}", place.asked().trim());
    assert!(shown.contains(&asked), "{asked}: {shown}");
    assert!(
        shown.contains("settings.json.before-tokenprobe-"),
        "{shown}"
    );
    assert!(shown.contains("setup uninstall"), "{shown}");
}

#[test]
fn a_copy_of_the_settings_is_left_and_spoken_of_only_when_they_change() {
    let place = Place::new("copy");
    fs::write(place.settings(), BEFORE).unwrap();
    place.ok(&INSTALL);
    let [copy] = place.copies().try_into().unwrap();
    assert_eq!(fs::read_to_string(copy).unwrap(), BEFORE);

    fs::remove_file(place.servers()).unwrap();
    let said = place.ok(&INSTALL);
    assert!(!said.contains("A copy of the file"), "{said}");
    assert_eq!(place.copies().len(), 1);
    assert_eq!(place.registered(), place.server_of(PROGRAM, "ledger.jsonl"));
}

#[test]
fn a_command_of_a_hook_succeeds_with_a_program_that_does_not_know_it() {
    let place = Place::new("older");
    place.ok(&INSTALL);
    let older = place.root.join("bin/older");
    let made = Command::new("/bin/sh")
        .args([
            "-c",
            r#"printf '#!/bin/sh\nexit 2\n' > "$1" && chmod 755 "$1""#,
        ])
        .arg("sh")
        .arg(&older)
        .status()
        .unwrap();
    assert!(made.success());
    for event in EVENTS {
        let command = commands(&place.value(), event).pop().unwrap();
        assert!(command.contains(PROGRAM) && command.ends_with("|| true"));
        let command = command.replace(PROGRAM, older.to_str().unwrap());
        let status = Command::new("/bin/sh")
            .args(["-c", &command])
            .status()
            .unwrap();
        assert!(status.success(), "{command}");
    }
}

#[test]
fn what_was_changed_since_stays() {
    let place = Place::new("since");
    place.ok(&INSTALL);
    let other = place.root.join("other.jsonl");
    let mut set = place.value();
    set["env"]["OTEL_LOGS_EXPORTER"] = "console".into();
    let by_hand = format!("tokenprobe --ledger {} hook || true", other.display());
    set["hooks"]["Stop"][0]["hooks"][0]["command"] = by_hand.clone().into();
    fs::write(place.settings(), set.to_string()).unwrap();
    let command = json!({ "command": "another", "args": ["serve"] });
    place.register(command);

    let said = place.ok(&UNINSTALL);
    let left = place.value();
    assert_eq!(left["env"], json!({ "OTEL_LOGS_EXPORTER": "console" }));
    assert_eq!(commands(&left, "Stop"), [by_hand.as_str()]);
    assert!(commands(&left, "UserPromptSubmit").is_empty());
    assert_eq!(place.registered(), ["another", "serve"]);
    assert!(!place.asked().contains("mcp remove"));
    for stays in ["env OTEL_LOGS_EXPORTER: changed", &by_hand, "another serve"] {
        assert!(said.contains(stays), "{stays}: {said}");
    }
}

#[test]
fn the_mcp_server_is_as_it_was_when_the_settings_cannot_be_written() {
    let place = Place::new("meddled");
    let meddled = "{\"model\": \"changed meanwhile\"}\n";
    place.tell_claude("meddles", meddled);
    fs::write(place.settings(), BEFORE).unwrap();
    let (_, why) = place.refused(&INSTALL);
    assert!(why.contains("changed meanwhile"), "{why}");
    assert_eq!(place.text(), meddled, "what another wrote is kept");
    assert!(place.registered().is_empty());
    assert!(!place.record().exists());

    // The one before is there again when it was to be replaced.
    fs::remove_file(place.root.join("bin/meddles")).unwrap();
    place.ok(&INSTALL);
    place.tell_claude("meddles", meddled);
    let out = place.run_with("other.jsonl", &place.path(), &INSTALL);
    assert!(!out.status.success(), "{out:?}");
    assert_eq!(place.text(), meddled);
    assert_eq!(place.registered(), place.server_of(PROGRAM, "ledger.jsonl"));
}

#[test]
fn a_hook_of_another_program_is_not_tokenprobes() {
    let place = Place::new("alike");
    let alike = "/opt/bin/another --ledger /srv/ledger.jsonl hook || true";
    let group = json!([{ "hooks": [{ "type": "command", "command": alike }] }]);
    let before = json!({ "hooks": { "Stop": group } }).to_string();
    fs::write(place.settings(), before).unwrap();
    place.ok(&INSTALL);
    assert_eq!(commands(&place.value(), "Stop")[0], alike);
    fs::remove_file(place.record()).unwrap();
    place.ok(&UNINSTALL);
    assert_eq!(commands(&place.value(), "Stop"), [alike]);
    assert!(urls(&place.value(), "Stop").is_empty());
}

#[test]
fn an_own_hook_of_another_timeout_is_replaced() {
    let place = Place::new("timeout");
    place.ok(&INSTALL);
    let wanted = place.value();
    let replaced = |groups: &[usize]| {
        let mut old = wanted.clone();
        for group in groups {
            old["hooks"]["Stop"][*group]["hooks"][0]["timeout"] = 99.into();
        }
        fs::write(place.settings(), old.to_string()).unwrap();
        place.ok(&INSTALL);
        place.value()
    };
    // The command and the hook that sends, both and then the one that sends alone.
    assert_eq!(replaced(&[0, 1]), wanted);
    assert_eq!(replaced(&[1]), wanted);
    // The command alone: what takes its place follows the hook that sends, which stays.
    let mut turned = wanted.clone();
    turned["hooks"]["Stop"].as_array_mut().unwrap().swap(0, 1);
    assert_eq!(replaced(&[0]), turned);
}

#[test]
fn the_marks_go_with_the_hooks() {
    let place = Place::new("marks");
    place.ok(&INSTALL);
    let marks = place.root.join("ledger.jsonl.hook");
    fs::create_dir(&marks).unwrap();
    fs::write(marks.join("session-a"), "p1").unwrap();
    place.ok(&UNINSTALL);
    assert!(!marks.exists());
}

#[test]
fn an_mcp_server_for_the_same_ledger_is_left_wherever_its_program_is() {
    let place = Place::new("elsewhere_program");
    let held = place.server_of("/opt/bin/tokenprobe", "ledger.jsonl");
    place.register(json!({ "command": held[0], "args": held[1..] }));
    place.ok(&INSTALL);
    assert_eq!(place.registered(), held);
    place.ok(&UNINSTALL);
    assert_eq!(place.registered(), held);
    assert!(place.asked().is_empty(), "{}", place.asked());
}

#[test]
fn an_mcp_server_that_is_not_tokenprobes_to_change_stops_the_install() {
    let place = Place::new("taken");
    fs::write(place.settings(), BEFORE).unwrap();
    let other = place.server_of(PROGRAM, "other.jsonl");
    let same = place.server_of("/opt/bin/another", "ledger.jsonl");
    for (server, said) in [
        (
            json!({ "command": other[0], "args": other[1..] }),
            "other.jsonl mcp",
        ),
        (
            json!({ "command": same[0], "args": same[1..] }),
            "/opt/bin/another",
        ),
        (json!({ "command": "alone" }), "it is alone"),
        (
            json!({ "type": "http", "url": "http://127.0.0.1/" }),
            "conflict",
        ),
    ] {
        place.register(server.clone());
        let held = fs::read(place.servers()).unwrap();
        let (shown, _) = place.refused(&INSTALL);
        assert!(shown.contains(said), "{said}: {shown}");
        assert_eq!(place.text(), BEFORE);
        assert_eq!(fs::read(place.servers()).unwrap(), held);
    }
    assert!(place.asked().is_empty(), "{}", place.asked());
}

#[test]
fn mcp_servers_that_cannot_be_read_stop_all_of_it() {
    let place = Place::new("unread");
    let broken = [
        "{ not json",
        "[]",
        r#"{"mcpServers": []}"#,
        r#"{"mcpServers": {"tokenprobe": "a"}}"#,
        r#"{"mcpServers": {"tokenprobe": {"command": 1}}}"#,
        r#"{"mcpServers": {"tokenprobe": {"command": "a", "args": "b"}}}"#,
    ];
    let refused = |args: &[&str], before: &str| {
        for text in broken {
            fs::write(place.servers(), text).unwrap();
            let (_, why) = place.refused(args);
            assert!(why.contains(".claude.json is left as it is"), "{why}");
            assert_eq!(place.text(), before);
        }
    };
    fs::write(place.settings(), BEFORE).unwrap();
    refused(&INSTALL, BEFORE);
    assert!(place.asked().is_empty());

    fs::remove_file(place.servers()).unwrap();
    place.ok(&INSTALL);
    refused(&UNINSTALL, &place.text());
    assert!(place.record().is_file());
    assert!(!place.asked().contains("mcp remove"));
}

#[test]
fn an_mcp_server_that_is_not_found_after_it_was_added_fails_the_install() {
    let place = Place::new("lost");
    fs::write(place.settings(), BEFORE).unwrap();
    place.tell_claude("elsewhere", "");
    let (_, why) = place.refused(&INSTALL);
    assert!(why.contains("elsewhere"), "{why}");
    assert!(
        why.contains("claude mcp remove --scope user tokenprobe"),
        "{why}"
    );
    assert_eq!(place.text(), BEFORE);
    assert!(!place.record().exists());
}

#[test]
fn an_mcp_server_that_is_gone_needs_no_claude_and_one_that_is_there_is_said() {
    let place = Place::new("no_claude");
    let nowhere = place.root.join("home").display().to_string();
    place.ok(&INSTALL);
    let out = place.run_with("ledger.jsonl", &nowhere, &UNINSTALL);
    assert!(!out.status.success(), "{out:?}");
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(
        why.contains("claude mcp remove --scope user tokenprobe"),
        "{why}"
    );
    assert!(place.value().get("hooks").is_none());
    assert!(place.record().is_file(), "what is left is still known");

    fs::remove_file(place.servers()).unwrap();
    let out = place.run_with("ledger.jsonl", &nowhere, &UNINSTALL);
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(said.contains("gone already"), "{said}");
    assert!(!place.record().exists());
}

#[test]
fn without_a_directory_named_the_files_are_those_of_the_home() {
    let place = Place::new("home");
    let home = place.root.join("home");
    let out = Command::new(PROGRAM)
        .arg("--ledger")
        .arg(place.root.join("ledger.jsonl"))
        .args(INSTALL)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env("HOME", &home)
        .env("PATH", place.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(home.join(".claude/settings.json").is_file());
    assert!(home.join(".claude.json").is_file());
}

#[test]
fn a_link_stays_a_link_and_the_permissions_stay() {
    let place = Place::new("link");
    let file = place.root.join("home/kept.json");
    fs::write(&file, BEFORE).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    symlink(&file, place.settings()).unwrap();
    place.ok(&["setup", "install", "--yes"]);
    assert!(fs::symlink_metadata(place.settings()).unwrap().is_symlink());
    assert_ne!(fs::read_to_string(&file).unwrap(), BEFORE);
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
}

/// The link goes on to name the program after an update; what it leads to now may not.
#[test]
fn a_program_started_by_a_link_is_named_by_the_link() {
    let place = Place::new("started_by_link");
    let link = place.root.join("bin/tokenprobe");
    symlink(PROGRAM, &link).unwrap();
    let out = Command::new(&link)
        .arg("--ledger")
        .arg(place.root.join("ledger.jsonl"))
        .arg("setup")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8(out.stdout).unwrap();
    let named = format!("{} --ledger ", link.display());
    assert!(said.contains(&named), "{named}: {said}");
    assert!(!said.contains(PROGRAM), "{said}");
}

#[test]
fn what_is_shown_is_what_is_installed() {
    let place = Place::new("shown");
    let shown = place.ok(&["setup"]);
    assert!(!place.settings().exists());
    place.ok(&["setup", "install", "--yes"]);
    let (_, hooks) = shown.split_once("undo it:\n{").unwrap();
    let (hooks, _) = hooks.split_once("\n}\n").unwrap();
    let hooks: Value = serde_json::from_str(&format!("{{{hooks}}}")).unwrap();
    assert_eq!(hooks["hooks"], place.value()["hooks"]);
    assert_eq!(hooks["permissions"], place.value()["permissions"]);
    let added = format!("claude {}", place.asked().trim());
    assert!(shown.contains(&added), "{added}: {shown}");
}

#[test]
fn without_a_record_the_hooks_of_tokenprobe_alone_are_taken_out() {
    let place = Place::new("unrecorded");
    fs::write(place.settings(), BEFORE).unwrap();
    place.ok(&["setup", "install", "--yes"]);
    fs::remove_file(place.record()).unwrap();
    let said = place.ok(&["setup", "uninstall", "--yes"]);
    assert!(said.contains("claude mcp remove"), "{said}");
    assert!(said.contains("mcp__tokenprobe__label"), "{said}");
    let left = place.value();
    assert_eq!(allowed(&left).len(), 2);
    assert_eq!(commands(&left, "Stop"), ["notify-me"]);
    for event in ["UserPromptSubmit", "SubagentStart", "PostToolUse"] {
        assert!(commands(&left, event).is_empty(), "{event}");
    }
    for event in SENDING {
        assert!(urls(&left, event).is_empty(), "{event}");
    }
    assert_eq!(left["env"]["OTEL_LOGS_EXPORTER"], "otlp");
    assert!(!place.asked().contains("mcp remove"));
}
