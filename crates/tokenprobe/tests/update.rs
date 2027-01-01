//! tokenprobe goes over to a later version that is signed, starts and can read the ledger, and to no
//! other. The releases are in a directory of the test, and signed with a key of it.
#![cfg(unix)]

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PROGRAM: &str = env!("CARGO_BIN_EXE_tokenprobe");
const SCRIPTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts");
/// The longest anything here is waited for.
const LONGEST: Duration = Duration::from_secs(90);
/// Time enough for a look that begins at the start of a process to leave its mark.
const A_WHILE: Duration = Duration::from_secs(1);

/// Makes the two keys, and what stands in for `sh`: it leaves a mark, and runs the installer it is
/// given with the key of the test in it.
const PREPARE: &str = r#"
set -eu
root="$1"
for key in ours other; do ssh-keygen -q -t ed25519 -N '' -C '' -f "$root/$key"; done
echo "release@tokenprobe namespaces=\"tokenprobe-release\" $(cut -d ' ' -f 1,2 "$root/ours.pub")" >"$root/signer"
mkdir "$root/bin"
cat >"$root/bin/sh" <<'STAND_IN'
#!/bin/sh
echo run >>"$TEST_ROOT/mark"
script="$(printf '%s\n' "$2" | awk -v signer="$(cat "$TEST_ROOT/signer")" '
    /^SIGNERS$/ { inside = 0 }
    !inside { print }
    /<<.SIGNERS.$/ { inside = 1; print signer }
')"
shift 2
exec /bin/sh -c "$script" "$@"
STAND_IN
chmod 755 "$root/bin/sh"
"#;

/// Puts a release there that is the latest: its version, what its program does, and the key.
const RELEASE: &str = r#"
set -eu
root="$1" scripts="$2" version="$3" program="$4" key="$5"
case "$(uname -m)" in x86_64 | amd64) target=x86_64 ;; *) target=aarch64 ;; esac
case "$(uname -s)" in Darwin) target=$target-apple-darwin ;; *) target=$target-unknown-linux-gnu ;; esac
at="$root/releases/download/v$version"
mkdir -p "$at" "$root/releases/latest/download" "$root/made"
printf '#!/bin/sh\n%s\n' "$program" >"$root/made/tokenprobe"
chmod 755 "$root/made/tokenprobe"
tar -czf "$at/tokenprobe-$version-$target.tar.gz" -C "$root/made" tokenprobe
bash "$scripts/release-list.sh" "$version" 0123456789abcdef "$at" >"$root/list"
mv "$root/list" "$at/release.txt"
ssh-keygen -q -Y sign -f "$root/$key" -n tokenprobe-release "$at/release.txt"
cp "$at/release.txt" "$at/release.txt.sig" "$root/releases/latest/download/"
"#;

fn bash(script: &str, args: &[&str]) {
    let out = Command::new("bash")
        .args(["-c", script, "bash"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

/// Waits until something is so.
fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let since = Instant::now();
    while !is_so() {
        assert!(since.elapsed() < LONGEST, "{what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// A home where the installer put this program as a version.
struct Place {
    root: PathBuf,
}

impl Place {
    fn of(test: &str, version: &str) -> Place {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("update_{test}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        bash(PREPARE, &[root.to_str().unwrap()]);
        let place = Place { root };
        let program = place.program(version);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        // This process writes no program: a file it holds open for writing cannot be run.
        fs::hard_link(PROGRAM, &program).unwrap();
        fs::create_dir_all(place.link().parent().unwrap()).unwrap();
        symlink(&program, place.link()).unwrap();
        place
    }

    fn data(&self) -> PathBuf {
        self.root.join("home/.local/share/tokenprobe")
    }

    fn versions(&self) -> PathBuf {
        self.data().join("versions")
    }

    fn program(&self, version: &str) -> PathBuf {
        self.versions().join(version).join("tokenprobe")
    }

    fn link(&self) -> PathBuf {
        self.root.join("home/.local/bin/tokenprobe")
    }

    /// Whether the link leads to this version.
    fn is_in_use(&self, version: &str) -> bool {
        fs::read_link(self.link()).unwrap() == self.program(version)
    }

    fn release_as(&self, version: &str, program: &str, key: &str) {
        let root = self.root.to_str().unwrap();
        bash(RELEASE, &[root, SCRIPTS, version, program, key]);
    }

    /// Gives out a program that says it is this version, and does all it is asked to.
    fn release(&self, version: &str) {
        self.release_as(version, &says(version), "ours");
    }

    /// The archives given out.
    fn archives(&self, version: &str) -> Vec<PathBuf> {
        let at = self
            .root
            .join("releases/download")
            .join(format!("v{version}"));
        let files = fs::read_dir(at).unwrap().map(|entry| entry.unwrap().path());
        files
            .filter(|file| file.extension().is_some_and(|kind| kind == "gz"))
            .collect()
    }

    /// How often the installer was run.
    fn runs(&self) -> usize {
        let mark = self.root.join("mark");
        if !mark.exists() {
            return 0;
        }
        fs::read_to_string(mark).unwrap().lines().count()
    }

    /// A program with this home, and with what stands in for `sh`.
    fn command(&self, program: &Path, args: &[&str]) -> Command {
        let searched = std::env::var_os("PATH").unwrap();
        let mut places = vec![self.root.join("bin")];
        places.extend(std::env::split_paths(&searched));
        let mut command = Command::new(program);
        command
            .arg("--ledger")
            .arg(self.root.join("ledger.jsonl"))
            .args(args)
            .env("HOME", self.root.join("home"))
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .env("PATH", std::env::join_paths(places).unwrap())
            .env("TEST_ROOT", &self.root)
            .env(
                "TOKENPROBE_RELEASES",
                format!("file://{}/releases", self.root.display()),
            );
        command
    }

    fn update(&self) -> Output {
        self.command(&self.link(), &["update"]).output().unwrap()
    }

    /// It fails for this reason, and this version stays in use.
    fn stays(&self, version: &str, why: &str) {
        let out = self.update();
        assert!(!out.status.success(), "{out:?}");
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(said.contains(why), "{said}");
        assert!(self.is_in_use(version));
    }
}

fn says(version: &str) -> String {
    format!("echo 'tokenprobe {version}'")
}

/// It went well, and says this.
fn said(out: &Output, text: &str) {
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains(text), "{said}");
}

/// A process that is ended with the test.
struct Running(Child);

impl Running {
    fn start(mut command: Command) -> Running {
        let started = command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        Running(started.unwrap())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The commands that look for a new version by themselves.
const BY_THEMSELVES: [&[&str]; 2] = [&["listen", "--port", "0"], &["mcp"]];

#[test]
fn a_later_version_is_put_in_place_and_the_one_before_stays_beside_it() {
    let place = Place::of("later", "1.0.0");
    place.release("1.1.0");
    said(&place.update(), "tokenprobe 1.1.0 is installed now");
    assert!(place.is_in_use("1.1.0"));
    assert!(place.program("1.0.0").exists());
}

#[test]
fn the_latest_is_not_said_to_be_installed_anew() {
    let place = Place::of("latest", "1.0.0");
    place.release("1.0.0");
    said(&place.update(), "there is no later version");
    assert!(place.is_in_use("1.0.0"));
}

#[test]
fn an_earlier_version_is_not_gone_back_to() {
    let place = Place::of("earlier", "1.1.0");
    place.release("1.0.0");
    place.stays("1.1.0", "1.1.0 is in use");
}

#[test]
fn a_file_that_was_changed_is_not_put_in_place() {
    let place = Place::of("changed", "1.0.0");
    place.release("1.1.0");
    let archives = place.archives("1.1.0");
    assert_eq!(archives.len(), 1);
    fs::write(&archives[0], "another").unwrap();
    place.stays("1.0.0", "is not the file that was signed");
}

#[test]
fn a_list_signed_by_another_key_is_not_believed() {
    let place = Place::of("other_key", "1.0.0");
    place.release_as("1.1.0", &says("1.1.0"), "other");
    place.stays("1.0.0", "is not signed by a key of tokenprobe");
}

#[test]
fn releases_that_cannot_be_reached_change_nothing() {
    let place = Place::of("unreached", "1.0.0");
    place.stays("1.0.0", "could not be fetched");
}

#[test]
fn a_version_that_does_not_start_is_not_put_in_place_and_not_fetched_again() {
    let place = Place::of("not_started", "1.0.0");
    place.release_as("1.1.0", "exit 1", "ours");
    place.stays("1.0.0", "started to say its version, fails");
    for archive in place.archives("1.1.0") {
        fs::remove_file(archive).unwrap();
    }
    place.stays("1.0.0", "was refused here before");
}

#[test]
fn a_version_that_cannot_read_the_ledger_is_not_put_in_place() {
    let place = Place::of("unread", "1.0.0");
    let program = format!(
        r#"case "$*" in "listen --check") echo "not for me: $TOKENPROBE_LEDGER" >&2; exit 1;; esac; {}"#,
        says("1.1.0")
    );
    place.release_as("1.1.0", &program, "ours");
    let ledger = place.root.join("ledger.jsonl");
    place.stays("1.0.0", &format!("not for me: {}", ledger.display()));
}

#[test]
fn it_looks_once_a_day_and_not_with_every_process() {
    let place = Place::of("once", "1.0.0");
    place.release("1.0.0");
    let looked = place.data().join("updates-looked");
    let begin = || Running::start(place.command(&place.link(), &["mcp"]));
    let first = begin();
    until("the first looks", || place.runs() == 1);
    let second = begin();
    thread::sleep(A_WHILE);
    assert_eq!(place.runs(), 1);
    drop((first, second));
    // What was written down is of a time long ago.
    fs::write(&looked, "1000").unwrap();
    let _third = begin();
    until("a day later it looks again", || place.runs() == 2);
}

#[test]
fn what_came_of_a_look_of_mcp_is_said_by_listen() {
    let place = Place::of("said", "1.0.0");
    place.release_as("1.1.0", "exit 1", "ours");
    let mcp = Running::start(place.command(&place.link(), &["mcp"]));
    let came = place.data().join("updates-came");
    until("mcp looked", || {
        fs::read_to_string(&came).is_ok_and(|kept| kept.lines().count() > 1)
    });
    drop(mcp);
    let (_listen, line) = first_said_by_listen(&place);
    assert!(line.contains("started to say its version, fails"), "{line}");
    assert_eq!(place.runs(), 1);
}

/// Starts `listen`, and waits for the first line it says.
fn first_said_by_listen(place: &Place) -> (Running, String) {
    let mut command = place.command(&place.link(), &["listen", "--port", "0"]);
    let mut listen = command
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(listen.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    (Running(listen), line)
}

/// Writes down that a version looked just now, and what came of it.
fn looked_just_now(place: &Place, came: &str) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    fs::write(
        place.data().join("updates-looked"),
        now.as_secs().to_string(),
    )
    .unwrap();
    fs::write(place.data().join("updates-came"), came).unwrap();
}

/// What a version that is not this one left there: one that names itself, and one of before that.
const OF_ANOTHER: [&str; 2] = [
    "0.0.2\ntokenprobe 0.0.3 is there",
    "tokenprobe 0.0.3 is there",
];

#[test]
fn what_holds_for_another_version_is_not_said_and_a_version_gone_back_to_stays_for_the_day() {
    for (at, came) in OF_ANOTHER.into_iter().enumerate() {
        let place = Place::of(&format!("another_{at}"), "1.0.0");
        place.release("1.1.0");
        looked_just_now(&place, came);
        let mut command = place.command(&place.link(), &["listen", "--port", "0"]);
        let mut listen = command
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stderr = listen.stderr.take().unwrap();
        let listen = Running(listen);
        thread::sleep(A_WHILE);
        drop(listen);
        let mut said = String::new();
        stderr.read_to_string(&mut said).unwrap();
        assert!(!said.contains("0.0.3"), "{said}");
        assert_eq!(place.runs(), 0, "{came}");
        assert!(place.is_in_use("1.0.0"));
    }
}

#[test]
fn that_a_version_was_put_in_place_is_for_that_one_to_say() {
    let place = Place::of("for_the_new", "1.0.0");
    place.release("1.1.0");
    said(&place.update(), "1.1.0 is installed now");
    let kept = fs::read_to_string(place.data().join("updates-came")).unwrap();
    assert_eq!(kept, "1.1.0\ntokenprobe 1.1.0 is installed now");
}

#[test]
fn what_is_turned_off_is_off_whatever_the_environment_says_of_the_data() {
    let place = Place::of("off_elsewhere", "1.0.0");
    place.release("1.1.0");
    let mut off = place.command(&place.link(), &["update", "--off"]);
    off.env("XDG_DATA_HOME", place.root.join("elsewhere"));
    assert!(off.status().unwrap().success());
    let _running = Running::start(place.command(&place.link(), &["mcp"]));
    thread::sleep(A_WHILE);
    assert_eq!(place.runs(), 0);
}

#[test]
fn of_two_at_once_one_updates_and_the_other_does_nothing() {
    let place = Place::of("two", "1.0.0");
    let at = |name: &str| place.root.join(name);
    // It is looked at until it is told to go on.
    let program = format!(
        "touch '{}'; while ! test -f '{}'; do sleep 0.05; done; {}",
        at("begun").display(),
        at("go").display(),
        says("1.1.0")
    );
    place.release_as("1.1.0", &program, "ours");
    let mut first = Running::start(place.command(&place.link(), &["update"]));
    until("the first has begun", || at("begun").exists());
    said(&place.update(), "another tokenprobe");
    assert_eq!(place.runs(), 1);
    assert!(place.is_in_use("1.0.0"));
    fs::write(at("go"), "").unwrap();
    assert!(first.0.wait().unwrap().success());
    assert!(place.is_in_use("1.1.0"));
}

#[test]
fn while_it_is_turned_off_no_command_looks_by_itself() {
    for args in BY_THEMSELVES {
        let place = Place::of(&format!("off_{}", args[0]), "1.0.0");
        place.release("1.1.0");
        let set = |to: &str| {
            let mut command = place.command(&place.link(), &["update", to]);
            assert!(command.status().unwrap().success());
        };
        set("--off");
        let running = Running::start(place.command(&place.link(), args));
        thread::sleep(A_WHILE);
        assert_eq!(place.runs(), 0, "{args:?}");
        drop(running);
        // The same command does look when it may, so the mark would have been there.
        set("--on");
        let _running = Running::start(place.command(&place.link(), args));
        until("it goes over by itself", || place.is_in_use("1.1.0"));
        assert_eq!(place.runs(), 1, "{args:?}");
    }
}

#[test]
fn a_build_from_source_looks_for_nothing() {
    let place = Place::of("source", "1.0.0");
    place.release("1.1.0");
    // This one is where it was built, and not where the installer puts one.
    let program = Path::new(PROGRAM);
    let out = place.command(program, &["update"]).output().unwrap();
    said(&out, "built from source");
    for args in BY_THEMSELVES {
        let _running = Running::start(place.command(program, args));
        thread::sleep(A_WHILE);
        assert_eq!(place.runs(), 0, "{args:?}");
    }
    assert!(place.is_in_use("1.0.0"));
}
