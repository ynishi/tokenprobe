//! `listen` goes over to the program that is put at the path it was started by, and to no other.
#![cfg(unix)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::{FdFlags, fcntl_setfd};
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_tokenprobe");
const RECORDS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/claude_code/two_prompts"
);
/// What tells a program of a socket that is handed to it.
const HANDED: [&str; 4] = [
    "LISTEN_FDS",
    "LISTEN_PID",
    "LISTEN_FDS_FIRST_FD",
    "LISTEN_FDNAMES",
];
/// The longest anything here is waited for.
const LONGEST: Duration = Duration::from_secs(90);

/// Waits until something is so.
fn until(what: &str, is_so: impl FnMut() -> bool) {
    until_or(|| what.to_string(), is_so);
}

/// Waits until something is so, and fails with what `else_said` gives when it does not come.
fn until_or(else_said: impl Fn() -> String, mut is_so: impl FnMut() -> bool) {
    let since = Instant::now();
    while !is_so() {
        assert!(since.elapsed() < LONGEST, "{}", else_said());
        thread::sleep(Duration::from_millis(20));
    }
}

/// An empty directory of a test.
fn place(test: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("switch_{test}"));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

/// Has a shell make the file beside `at` and put it there in one go. This process does not write it:
/// a file it holds open for writing cannot be run.
fn put(script: &str, from: &str, at: &Path) {
    let made = Command::new("/bin/sh")
        .args(["-c", &format!(r#"{script} && mv -f "$2.new" "$2""#), "sh"])
        .arg(from)
        .arg(at)
        .status()
        .unwrap();
    assert!(made.success());
}

/// Puts a copy of tokenprobe at a path: another file each time.
fn put_program(at: &Path) {
    put(r#"cp "$1" "$2.new""#, PROGRAM, at);
}

/// Puts a program of the test at a path.
fn put_script(text: &str, at: &Path) {
    let script = r#"printf '#!/bin/sh\n%s\n' "$1" > "$2.new" && chmod 755 "$2.new""#;
    put(script, text, at);
}

/// What a stream says, as it comes.
fn heard(from: impl Read + Send + 'static) -> Arc<Mutex<String>> {
    let said = Arc::new(Mutex::new(String::new()));
    let to = Arc::clone(&said);
    thread::spawn(move || {
        for line in BufReader::new(from).lines() {
            let Ok(line) = line else { return };
            let mut said = to.lock().unwrap();
            said.push_str(&line);
            said.push('\n');
        }
    });
    said
}

struct Running {
    child: Child,
    port: u16,
    out: Arc<Mutex<String>>,
    err: Arc<Mutex<String>>,
}

impl Running {
    /// Starts the `listen` of a program for the ledger in `root`.
    fn start(program: &Path, root: &Path) -> Running {
        let mut command = Command::new(program);
        for variable in HANDED {
            command.env_remove(variable);
        }
        let mut child = command
            .arg("--ledger")
            .arg(root.join("ledger.jsonl"))
            .args(["listen", "--port", "0"])
            .env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"))
            .env("HOME", env!("CARGO_TARGET_TMPDIR"))
            .env_remove("CLAUDE_CONFIG_DIR")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = heard(child.stdout.take().unwrap());
        let err = heard(child.stderr.take().unwrap());
        let mut running = Running {
            child,
            port: 0,
            out,
            err,
        };
        until("it listens", || !running.listening().is_empty());
        let line = running.listening().remove(0);
        running.port = line.rsplit(':').next().unwrap().parse().unwrap();
        running
    }

    /// What was said of the place listened at: a line for each program that began.
    fn listening(&self) -> Vec<String> {
        let out = self.out.lock().unwrap();
        out.lines()
            .filter(|line| line.starts_with("listening on "))
            .map(str::to_string)
            .collect()
    }

    fn complained(&self) -> String {
        self.err.lock().unwrap().clone()
    }

    /// Waits until another program went on in its place.
    fn switched(&self) {
        let missing = || format!("no other program goes on: {}", self.complained());
        until_or(missing, || self.listening().len() > 1);
    }

    /// Has it keep a call. One that a busy disk kept from being written in time is sent again, as the
    /// client sends it.
    fn keeps(&self, call: &str) {
        let again = Sent::Answered("503".to_string());
        until("it is kept", || {
            let sent = send(self.port, call);
            assert!(sent == received() || sent == again, "{sent:?}");
            sent == received()
        });
    }

    /// Asks it something that needs no ledger, and waits for the answer.
    fn answers(&self) {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).unwrap();
        stream.set_read_timeout(Some(LONGEST)).unwrap();
        let asked = format!(
            "GET /v1/who HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            self.port
        );
        stream.write_all(asked.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    }

    fn terminate(&self) {
        let id = self.child.id().to_string();
        assert!(Command::new("kill").arg(id).status().unwrap().success());
    }

    /// Stops it, and sees that it ended well.
    fn stop(mut self) {
        self.terminate();
        self.ended_well();
    }

    fn ended_well(&mut self) {
        let mut ended = None;
        until("it ends", || {
            ended = self.child.try_wait().unwrap();
            ended.is_some()
        });
        assert!(ended.unwrap().success(), "{}", self.complained());
    }
}

/// A test that fails leaves none behind.
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What came of a request.
#[derive(Debug, PartialEq, Eq)]
enum Sent {
    /// It was answered with this status.
    Answered(String),
    /// No one listened.
    Refused,
    /// The connection was closed with no answer.
    Unanswered,
}

fn received() -> Sent {
    Sent::Answered("200".to_string())
}

/// Sends the event of a call, on a connection of its own.
fn send(port: u16, call: &str) -> Sent {
    let text = |value: &str| json!({ "stringValue": value });
    let count = |value: u32| json!({ "intValue": value });
    let attributes: Vec<Value> = [
        ("event.name", text("api_request")),
        ("session.id", text("c5000000-0000-4000-8000-000000000000")),
        ("prompt.id", text("c5000000-0000-4000-8000-0000000000b1")),
        ("request_id", text(call)),
        ("model", text("model-a")),
        ("input_tokens", count(1)),
        ("output_tokens", count(2)),
        ("cache_read_tokens", count(3)),
        ("cache_creation_tokens", count(4)),
    ]
    .into_iter()
    .map(|(key, value)| json!({ "key": key, "value": value }))
    .collect();
    let record = json!({ "timeUnixNano": "1796187600000000000", "attributes": attributes });
    let body = json!({ "resourceLogs": [{ "scopeLogs": [{ "logRecords": [record] }] }] });
    let body = body.to_string();

    let mut stream = match TcpStream::connect((Ipv4Addr::LOCALHOST, port)) {
        Ok(stream) => stream,
        Err(why) if why.kind() == ErrorKind::ConnectionRefused => return Sent::Refused,
        Err(why) => panic!("{why}"),
    };
    stream.set_read_timeout(Some(LONGEST)).unwrap();
    let request = format!("{}{body}", headers(port, body.len()));
    if stream.write_all(request.as_bytes()).is_err() {
        return Sent::Unanswered;
    }
    let mut answer = Vec::new();
    // A connection that is cut off can fail after its answer came, or before.
    let _ = stream.read_to_end(&mut answer);
    let answer = String::from_utf8(answer).unwrap();
    match answer.split(' ').nth(1) {
        Some(status) => Sent::Answered(status.to_string()),
        None => Sent::Unanswered,
    }
}

fn headers(port: u16, length: usize) -> String {
    format!(
        "POST /v1/logs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {length}\r\n\r\n"
    )
}

/// The calls on the rows of the ledger in `root`.
fn calls(root: &Path) -> BTreeSet<String> {
    let out = Command::new(PROGRAM)
        .arg("--ledger")
        .arg(root.join("ledger.jsonl"))
        .arg("rows")
        // The settings of whoever runs the test limit nothing here.
        .env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"))
        .env("HOME", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let rows = String::from_utf8(out.stdout).unwrap();
    rows.lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|row| row["row"] == "call")
        .map(|row| row["call"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn another_program_goes_on_in_the_same_process_and_at_the_same_port() {
    let root = place("same");
    let program = root.join("tokenprobe");
    put_program(&program);
    let mut running = Running::start(&program, &root);
    running.keeps("req_before");
    put_program(&program);
    running.switched();
    assert!(running.child.try_wait().unwrap().is_none());
    let listening = running.listening();
    assert_eq!(listening[0], listening[1]);
    running.keeps("req_after");
    // The process that was started is the one that has the socket now, and it stops as before.
    running.stop();
    let told = ["req_before", "req_after"].map(String::from);
    assert_eq!(calls(&root), BTreeSet::from(told));
}

#[test]
fn no_connection_is_refused_meanwhile_and_what_was_received_is_kept() {
    let root = place("meanwhile");
    let program = root.join("tokenprobe");
    put_program(&program);
    let running = Running::start(&program, &root);
    let port = running.port;
    let is_over = Arc::new(AtomicBool::new(false));
    let over = Arc::clone(&is_over);
    let sending = thread::spawn(move || {
        let mut sent = Vec::new();
        while !over.load(Ordering::SeqCst) {
            let call = format!("req_{}", sent.len());
            sent.push((send(port, &call), call));
            thread::sleep(Duration::from_millis(5));
        }
        sent
    });
    put_program(&program);
    running.switched();
    running.keeps("req_after");
    is_over.store(true, Ordering::SeqCst);
    let sent = sending.join().unwrap();
    running.stop();

    let kept = calls(&root);
    for (came, call) in &sent {
        assert_ne!(*came, Sent::Refused, "{call}");
        if *came == received() {
            assert!(kept.contains(call), "{call}");
        }
    }
    assert!(sent.iter().any(|(came, _)| *came == received()));
}

#[test]
fn a_program_that_fails_its_check_is_said_once_and_the_next_that_passes_goes_on() {
    let root = place("broken");
    let program = root.join("tokenprobe");
    put_program(&program);
    let running = Running::start(&program, &root);
    put_script("echo 'error: broken on purpose' >&2; exit 1", &program);
    let said = || running.complained().matches("broken on purpose").count();
    until("why is said", || said() > 0);
    running.keeps("req_still");
    put_program(&program);
    running.switched();
    assert_eq!(said(), 1, "{}", running.complained());
    running.keeps("req_after");
    running.stop();
}

#[test]
fn a_program_that_passes_its_check_and_cannot_be_started_leaves_the_old_one_receiving() {
    let root = place("not_started");
    let program = root.join("tokenprobe");
    put_program(&program);
    let running = Running::start(&program, &root);
    running.keeps("req_before");
    // What tells the file from another stays the same, and it can be run no more.
    put_script(r#"chmod -x "$0""#, &program);
    until("why is said", || {
        running.complained().contains("start `listen` again")
    });
    running.keeps("req_after");
    assert_eq!(running.listening().len(), 1);
    #[cfg(target_os = "linux")]
    assert!(
        catches_a_closed_pipe(running.child.id()),
        "a closed pipe would end it"
    );
    running.stop();
    let told = ["req_before", "req_after"].map(String::from);
    assert_eq!(calls(&root), BTreeSet::from(told));
}

#[test]
fn a_ledger_that_cannot_be_read_when_the_change_fails_does_not_end_the_old_one() {
    let root = place("not_started_unread");
    let program = root.join("tokenprobe");
    put_program(&program);
    let running = Running::start(&program, &root);
    running.keeps("req_before");
    let events = root.join("ledger.store").join("events.db");
    assert!(events.exists());
    // The two beside it go as well: SQLite would read what was received back out of them.
    let script = format!(
        r#"rm -f '{0}' '{0}-wal' '{0}-shm'; echo 'this is no database' > '{0}'; chmod -x "$0""#,
        events.display()
    );
    put_script(&script, &program);
    until("why is said", || {
        running.complained().contains("start `listen` again")
    });
    // It is not kept, and the sender is told so: it sends it again.
    assert_eq!(
        send(running.port, "req_after"),
        Sent::Answered("503".to_string())
    );
    running.stop();
}

#[test]
fn a_stop_while_the_requests_that_came_are_answered_is_a_stop() {
    let root = place("stop_in_grace");
    let program = root.join("tokenprobe");
    put_program(&program);
    let mut running = Running::start(&program, &root);
    let at = |name: &str| root.join(name);
    // Its check waits until it is told to go.
    let script = format!(
        r#"case "$*" in
*--check) touch '{}'; while ! test -f '{}'; do sleep 0.05; done;;
*) touch '{}';;
esac"#,
        at("checking").display(),
        at("go").display(),
        at("begun").display()
    );
    put_script(&script, &program);
    until("it is checked", || at("checking").exists());
    let mut stalled = TcpStream::connect((Ipv4Addr::LOCALHOST, running.port)).unwrap();
    let begun = format!("{}{{", headers(running.port, 10));
    stalled.write_all(begun.as_bytes()).unwrap();
    // One that came later is answered, so that one was taken.
    running.answers();
    fs::write(at("go"), "").unwrap();
    // Time enough to go on from the check, and well under what a body is waited for.
    thread::sleep(Duration::from_secs(1));
    running.terminate();
    running.ended_well();
    assert!(!at("begun").exists());
}

/// Whether a process goes on when it writes to a pipe that no one reads.
#[cfg(target_os = "linux")]
fn catches_a_closed_pipe(id: u32) -> bool {
    let status = fs::read_to_string(format!("/proc/{id}/status")).unwrap();
    let of = |name: &str| {
        let line = status.lines().find_map(|line| line.strip_prefix(name));
        u64::from_str_radix(line.unwrap().trim(), 16).unwrap()
    };
    let pipe = 1 << (signal_hook::consts::SIGPIPE - 1);
    (of("SigCgt:") | of("SigIgn:")) & pipe != 0
}

#[test]
fn a_link_that_leads_to_another_program_is_followed() {
    let root = place("link");
    let (one, other) = (root.join("one"), root.join("other"));
    put_program(&one);
    put_program(&other);
    let link = root.join("tokenprobe");
    symlink(&one, &link).unwrap();
    let running = Running::start(&link, &root);
    let changed = root.join("changed");
    symlink(&other, &changed).unwrap();
    fs::rename(&changed, &link).unwrap();
    running.switched();
    running.keeps("req_after");
    running.stop();
}

#[test]
fn a_program_that_comes_while_another_is_checked_is_not_started_unchecked() {
    let root = place("overtaken");
    let program = root.join("tokenprobe");
    put_program(&program);
    let running = Running::start(&program, &root);
    let at = |name: &str| root.join(name);
    // The first passes its check once it is told to go, and the second fails its own. Each writes
    // down what it was started with.
    let first = format!(
        r#"echo "$*" >> '{}'; while ! test -f '{}'; do sleep 0.05; done"#,
        at("first").display(),
        at("go").display()
    );
    put_script(&first, &program);
    until("the first is checked", || at("first").exists());
    let second = format!(r#"echo "$*" >> '{}'; exit 1"#, at("second").display());
    put_script(&second, &program);
    fs::write(at("go"), "").unwrap();
    until("the second is refused", || {
        running.complained().contains("cannot take the place")
    });
    for name in ["first", "second"] {
        let started = fs::read_to_string(at(name)).unwrap();
        assert!(!started.is_empty());
        assert!(
            started.lines().all(|args| args.ends_with(" --check")),
            "{name}: {started}"
        );
    }
    assert_eq!(running.listening().len(), 1);
    running.keeps("req_still");
    running.stop();
}

#[test]
fn a_stop_during_a_check_ends_both() {
    let root = place("stopped");
    let program = root.join("tokenprobe");
    put_program(&program);
    let mut running = Running::start(&program, &root);
    let named = root.join("process");
    let script = format!(
        "echo $$ > '{0}.new' && mv '{0}.new' '{0}'; exec sleep 600",
        named.display()
    );
    put_script(&script, &program);
    until("it is checked", || named.exists());
    let checked = fs::read_to_string(&named).unwrap().trim().to_string();
    let since = Instant::now();
    running.terminate();
    running.ended_well();
    // Well before the check would have been given up.
    assert!(since.elapsed() < Duration::from_secs(30));
    until("the check is ended", || {
        let asked = Command::new("kill")
            .args(["-0", &checked])
            .stderr(Stdio::null())
            .status();
        !asked.unwrap().success()
    });
}

#[test]
fn a_body_that_stops_half_way_does_not_hold_the_change_for_ever() {
    let root = place("stalled");
    let program = root.join("tokenprobe");
    put_program(&program);
    let running = Running::start(&program, &root);
    let at = |name: &str| root.join(name);
    // The program, but its check waits until it is told to go.
    let script = format!(
        r#"case "$*" in *--check) touch '{}'; while ! test -f '{}'; do sleep 0.05; done;; esac
exec '{PROGRAM}' "$@""#,
        at("checking").display(),
        at("go").display()
    );
    put_script(&script, &program);
    until("it is checked", || at("checking").exists());
    let mut stalled = TcpStream::connect((Ipv4Addr::LOCALHOST, running.port)).unwrap();
    let begun = format!("{}{{", headers(running.port, 10));
    stalled.write_all(begun.as_bytes()).unwrap();
    // One that came later is answered, so that one was taken.
    running.answers();
    fs::write(at("go"), "").unwrap();
    running.switched();
    running.keeps("req_after");
    drop(stalled);
    running.stop();
}

/// Every file of the ledger in `root`, with what it holds.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let Ok(entries) = fs::read_dir(root.join("ledger.store")) else {
        return BTreeMap::new();
    };
    entries
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.clone(), fs::read(path).unwrap()))
        .collect()
}

#[test]
fn a_check_tells_whether_the_ledger_can_be_read_and_changes_nothing() {
    let root = place("check");
    // It is held by another all the while.
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let run = |args: &[&str]| {
        let ledger = root.join("ledger.jsonl");
        let mut command = Command::new(PROGRAM);
        command.arg("--ledger").arg(ledger).args(args);
        // The settings of whoever runs the test name no repository here.
        command.env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"));
        command.env("HOME", env!("CARGO_TARGET_TMPDIR"));
        command.env_remove("CLAUDE_CONFIG_DIR");
        command.output().unwrap()
    };
    let check = ["listen", "--port", &port, "--check"];

    let out = run(&check);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);

    assert!(run(&["import", RECORDS]).status.success());
    let held = files(&root);
    assert!(!held.is_empty());
    let out = run(&check);
    assert!(out.status.success(), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert_eq!(files(&root), held);

    let calls = root.join("ledger.store").join("call.db");
    assert!(held.contains_key(&calls));
    fs::write(&calls, "no database ".repeat(1000)).unwrap();
    let held = files(&root);
    let out = run(&check);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stderr.starts_with(b"tokenprobe: "), "{out:?}");
    assert_eq!(files(&root), held);
}

/// What `listen` says when it does not start with sockets handed to it from this one on.
fn refused(test: &str, first: &TcpListener, count: &str) -> String {
    // What is started has the socket too.
    fcntl_setfd(first, FdFlags::empty()).unwrap();
    let mut command = Command::new(PROGRAM);
    for variable in HANDED {
        command.env_remove(variable);
    }
    let mut child = command
        .arg("--ledger")
        .arg(place(test).join("ledger.jsonl"))
        .args(["listen", "--port", "0"])
        .env("LISTEN_FDS", count)
        .env("LISTEN_FDS_FIRST_FD", first.as_raw_fd().to_string())
        .env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"))
        .env("HOME", env!("CARGO_TARGET_TMPDIR"))
        .env_remove("CLAUDE_CONFIG_DIR")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = child.stderr.take().unwrap();
    let since = Instant::now();
    let ended = loop {
        if let Some(ended) = child.try_wait().unwrap() {
            break ended;
        }
        if since.elapsed() > LONGEST {
            let _ = child.kill();
            let _ = child.wait();
            panic!("it goes on");
        }
        thread::sleep(Duration::from_millis(20));
    };
    assert!(!ended.success());
    let mut why = String::new();
    said.read_to_string(&mut why).unwrap();
    why
}

#[test]
fn a_socket_that_is_handed_on_has_to_be_one_and_at_the_loopback_address() {
    let everywhere = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    let why = refused("handed_everywhere", &everywhere, "1");
    assert!(why.contains("events are received at 127.0.0.1"), "{why}");
    let here = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let why = refused("handed_two", &here, "2");
    assert!(why.contains("more than one socket"), "{why}");
}
