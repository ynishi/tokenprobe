//! `tokenprobe listen`, run as a program: it is started on a port the system
//! chooses, spoken to with hand-written HTTP/1.1 over a plain TCP connection, and
//! stopped. The body sent is a synthetic one of the core's fixtures (made-up
//! data; see their README). Every test has a ledger directory of its own under
//! the target directory, and a child process that is killed whatever happens.
//!
//! Nothing here waits for a time: the program says when it listens (a line on
//! its standard output) and when it has stopped (the end of that output). A
//! watchdog kills a child that does none of these, so that a stuck program
//! fails its test and does not stop the others.
#![cfg(feature = "cli")]

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use serde_json::Value;

/// The number of calls in the fixture `calls.json`.
const CALLS: u64 = 3;

/// The longest body `listen` takes, as the crate doc states it.
const MAX_BODY: usize = 4 * 1024 * 1024;

/// How long a child may live before the watchdog kills it. It is longer than
/// the 10 seconds `listen` waits for open connections.
const WATCHDOG: Duration = Duration::from_secs(30);

/// How long a read of an answer may take.
const READ_TIMEOUT: Duration = Duration::from_secs(15);

/// The body of the fixture `calls.json`.
fn body() -> Vec<u8> {
    fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tokenprobe-core/tests/fixtures/claude_code_events/calls.json"),
    )
    .expect("the fixture is readable")
}

/// An empty directory for the test `name`, to hold a ledger. The process's id
/// is in its name, so that a run of the tests that goes on at the same time
/// does not remove it.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("listen")
        .join(format!("{name}-{}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// Sends the signal `name` to the process `pid`; whether it was delivered.
#[cfg(unix)]
fn signal_process(pid: u32, name: &str) -> bool {
    Command::new("kill")
        .args(["-s", name, &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .expect("kill runs")
        .success()
}

/// A running `tokenprobe listen`. Dropping it kills the process.
struct Listener {
    child: Child,
    stdout: BufReader<ChildStdout>,
    port: u16,
    ledger: PathBuf,
    /// Dropping it tells the watchdog that the child is done with.
    _done: Sender<()>,
}

impl Listener {
    /// Starts `listen --port 0` over a fresh ledger and reads the line that says
    /// where it listens.
    fn start(name: &str, json: bool) -> Self {
        let ledger = fresh_dir(name);
        let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
        command.arg("--ledger").arg(&ledger);
        if json {
            command.arg("--json");
        }
        command
            .args(["listen", "--port", "0"])
            .env_remove("TOKENPROBE_LEDGER")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().expect("the program starts");
        let stdout = BufReader::new(child.stdout.take().expect("standard output is piped"));

        // The watchdog kills the child when the guard has not been dropped in
        // time; the guard's drop ends the watchdog.
        let (done, watch) = mpsc::channel::<()>();
        #[cfg(unix)]
        {
            let pid = child.id();
            thread::spawn(move || {
                if watch
                    .recv_timeout(WATCHDOG)
                    .is_err_and(|error| error == mpsc::RecvTimeoutError::Timeout)
                {
                    signal_process(pid, "KILL");
                }
            });
        }
        #[cfg(not(unix))]
        drop(watch);

        // The guard exists before anything can fail.
        let mut listener = Self {
            child,
            stdout,
            port: 0,
            ledger,
            _done: done,
        };

        let mut line = String::new();
        let read = listener
            .stdout
            .read_line(&mut line)
            .expect("the first line is read");
        assert!(
            read > 0,
            "the program ended before it said where it listens"
        );
        assert!(line.ends_with('\n'), "{line:?}");
        let endpoint = if json {
            let document: Value = serde_json::from_str(&line).expect("one JSON document");
            assert_eq!(document["v"], 1);
            document["listening"].as_str().expect("a text").to_owned()
        } else {
            line.trim_end()
                .strip_prefix("listening: ")
                .unwrap_or_else(|| panic!("an unexpected first line {line:?}"))
                .to_owned()
        };
        let port = endpoint
            .strip_prefix("http://127.0.0.1:")
            .unwrap_or_else(|| panic!("an unexpected endpoint {endpoint:?}"));
        listener.port = port.parse().expect("a port number");
        assert_ne!(listener.port, 0);
        listener
    }

    /// Sends the signal `name` (`TERM`, `INT`) to the process.
    #[cfg(unix)]
    fn signal(&self, name: &str) {
        assert!(signal_process(self.child.id(), name));
    }

    /// Waits for the process to end, and returns its exit code and the rest of
    /// its standard output.
    #[cfg(unix)]
    fn finish(&mut self) -> (Option<i32>, String) {
        let mut rest = String::new();
        self.stdout
            .read_to_string(&mut rest)
            .expect("the rest is read");
        let status = self.child.wait().expect("the process ends");
        (status.code(), rest)
    }

    /// Stops it with SIGTERM and returns the one JSON document it prints.
    #[cfg(unix)]
    fn stop_json(&mut self) -> Value {
        self.signal("TERM");
        let (code, rest) = self.finish();
        assert_eq!(code, Some(0), "{rest}");
        assert_eq!(rest.matches('\n').count(), 1, "{rest:?}");
        serde_json::from_str(&rest).expect("one JSON document")
    }

    /// The number of calls the ledger holds, as `report` says.
    fn calls(&self) -> u64 {
        let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
            .arg("--ledger")
            .arg(&self.ledger)
            .args(["--json", "report"])
            .env_remove("TOKENPROBE_LEDGER")
            .output()
            .expect("report runs");
        assert_eq!(output.status.code(), Some(0));
        let report: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
        report["calls"].as_u64().expect("a count")
    }

    /// `POST path` with the headers a correct request has (`Host` and
    /// `Content-Type`), except those that `headers` names, and `headers` as
    /// they are.
    fn post(&self, path: &str, headers: &[&str], body: &[u8]) -> Response {
        let names = |name: &str| {
            headers.iter().any(|header| {
                header
                    .split(':')
                    .next()
                    .is_some_and(|given| given.eq_ignore_ascii_case(name))
            })
        };
        let mut request = format!(
            "POST {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        if !names("host") {
            request.push_str(&format!("Host: 127.0.0.1:{}\r\n", self.port));
        }
        if !names("content-type") {
            request.push_str("Content-Type: application/json\r\n");
        }
        for header in headers {
            request.push_str(header);
            request.push_str("\r\n");
        }
        request.push_str("\r\n");
        let mut bytes = request.into_bytes();
        bytes.extend_from_slice(body);
        self.send(&bytes)
    }

    /// Sends the bytes as they are and reads the answer to its end. A read that
    /// does not end in time, or breaks, is a failure.
    fn send(&self, request: &[u8]) -> Response {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connects");
        stream
            .set_read_timeout(Some(READ_TIMEOUT))
            .expect("a timeout is set");
        stream
            .set_write_timeout(Some(READ_TIMEOUT))
            .expect("a timeout is set");
        stream.write_all(request).expect("the request is sent");
        let mut answer = Vec::new();
        match stream.read_to_end(&mut answer) {
            Ok(_) => {}
            // A server that answers and closes with something of the request
            // unread resets the connection; what was read is the answer, when
            // it holds a whole head.
            Err(error)
                if error.kind() == ErrorKind::ConnectionReset
                    && String::from_utf8_lossy(&answer).contains("\r\n\r\n") => {}
            Err(error) => panic!("the answer could not be read: {error}"),
        }
        Response::parse(&answer)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// An HTTP/1.1 answer.
struct Response {
    status: u16,
    head: String,
    body: String,
}

impl Response {
    fn parse(answer: &[u8]) -> Self {
        let text = String::from_utf8_lossy(answer).into_owned();
        let (head, body) = text
            .split_once("\r\n\r\n")
            .unwrap_or_else(|| panic!("no answer in {text:?}"));
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .and_then(|code| code.parse().ok())
            .unwrap_or_else(|| panic!("no status in {head:?}"));
        Self {
            status,
            head: head.to_ascii_lowercase(),
            body: body.to_owned(),
        }
    }

    /// An answer of 200 and an empty JSON object.
    fn assert_received(&self) {
        assert_eq!(self.status, 200, "{}", self.head);
        assert!(
            self.head.contains("content-type: application/json"),
            "{}",
            self.head
        );
        assert_eq!(self.body, "{}");
    }

    /// An answer with this status that says nothing in its body.
    fn assert_refused(&self, status: u16) {
        assert_eq!(self.status, status, "{}", self.head);
        assert_eq!(self.body, "", "{}", self.head);
    }
}

#[test]
fn logs_are_received_into_the_ledger_and_the_same_body_again_adds_nothing() {
    let listener = Listener::start("logs", false);
    assert_eq!(listener.calls(), 0);

    listener.post("/v1/logs", &[], &body()).assert_received();
    assert_eq!(listener.calls(), CALLS);

    listener.post("/v1/logs", &[], &body()).assert_received();
    assert_eq!(listener.calls(), CALLS);
}

#[test]
fn a_content_type_with_a_parameter_and_an_identity_encoding_pass() {
    let listener = Listener::start("parameters", false);
    listener
        .post(
            "/v1/logs",
            &[
                "Content-Type: application/json; charset=utf-8",
                "Content-Encoding: identity",
            ],
            &body(),
        )
        .assert_received();
    assert_eq!(listener.calls(), CALLS);
    // The Host may be the name, with the port.
    let host = format!("Host: localhost:{}", listener.port);
    listener
        .post("/v1/metrics", &[host.as_str()], &body())
        .assert_received();
}

#[test]
fn metrics_are_answered_and_not_read() {
    let listener = Listener::start("metrics", false);
    listener.post("/v1/metrics", &[], &body()).assert_received();
    assert_eq!(listener.calls(), 0);
}

#[test]
fn another_path_is_404_and_another_method_is_405() {
    let listener = Listener::start("paths", false);
    assert_eq!(listener.post("/v1/traces", &[], b"{}").status, 404);
    assert_eq!(listener.post("/", &[], b"{}").status, 404);
    let get = listener.send(
        format!(
            "GET /v1/logs HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            listener.port
        )
        .as_bytes(),
    );
    assert_eq!(get.status, 405);
    assert_eq!(listener.calls(), 0);
}

#[cfg(unix)]
#[test]
fn the_same_checks_refuse_both_paths_and_every_refusal_is_counted() {
    let mut listener = Listener::start("guard", true);
    let wrong_host = "Host: example.test";
    let other_port = format!("Host: 127.0.0.1:{}", u32::from(listener.port) + 1);
    for path in ["/v1/logs", "/v1/metrics"] {
        // A page of a browser sends an Origin.
        listener
            .post(path, &["Origin: http://example.test"], &body())
            .assert_refused(403);
        // A name that was made to point here, or another port.
        listener
            .post(path, &[wrong_host], &body())
            .assert_refused(403);
        listener
            .post(path, &[other_port.as_str()], &body())
            .assert_refused(403);
        // What a form can send.
        listener
            .post(path, &["Content-Type: text/plain"], &body())
            .assert_refused(415);
        listener
            .post(
                path,
                &["Content-Type: application/x-www-form-urlencoded"],
                &body(),
            )
            .assert_refused(415);
        // Compressed.
        listener
            .post(path, &["Content-Encoding: gzip"], &body())
            .assert_refused(415);
    }
    assert_eq!(listener.calls(), 0);

    // Too long by its declared length: the head only is sent, and the answer
    // does not wait for a body.
    listener
        .send(
            format!(
                "POST /v1/logs HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                listener.port,
                MAX_BODY + 1
            )
            .as_bytes(),
        )
        .assert_refused(413);
    assert_eq!(listener.calls(), 0);

    let totals = listener.stop_json();
    assert_eq!(totals["refused"], 13);
    assert_eq!(totals["bodies"], 0);
    assert_eq!(totals["failed"], 0);
}

#[cfg(unix)]
#[test]
fn a_body_of_exactly_the_limit_is_taken_and_a_chunked_one_over_it_is_413() {
    let mut listener = Listener::start("limit", true);
    // Not events, but a body: it is read, and counted unreadable by the core.
    listener
        .post("/v1/logs", &[], &vec![b' '; MAX_BODY])
        .assert_received();

    // No length is declared: the limit is found while the body is read. Every
    // byte sent is read before the answer, so that nothing is left unread.
    let mut request = format!(
        "POST /v1/logs HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n",
        listener.port,
        MAX_BODY + 1
    )
    .into_bytes();
    request.extend(std::iter::repeat_n(b' ', MAX_BODY + 1));
    listener.send(&request).assert_refused(413);

    let totals = listener.stop_json();
    assert_eq!(totals["bodies"], 1);
    assert_eq!(totals["refused"], 1);
}

#[cfg(unix)]
#[test]
fn a_body_that_is_not_events_is_counted_unreadable_and_answered_200() {
    let mut listener = Listener::start("unreadable", true);
    listener
        .post("/v1/logs", &[], b"this is not JSON")
        .assert_received();
    assert_eq!(listener.calls(), 0);

    let totals = listener.stop_json();
    assert_eq!(totals["bodies"], 1);
    assert_eq!(totals["unreadable"], 1);
    assert_eq!(totals["stored"], 0);
}

#[cfg(unix)]
#[test]
fn a_ledger_that_cannot_take_a_delivery_is_503_and_its_error_is_in_the_output() {
    let mut listener = Listener::start("unavailable", true);
    // A file where the ledger's directory of facts is: nothing can be stored
    // under it, whoever runs the test.
    let facts = listener.ledger.join("facts");
    assert!(facts.is_dir(), "the layout of the ledger changed");
    fs::remove_dir_all(&facts).expect("the facts are removed");
    fs::write(&facts, b"not a directory").expect("the file is written");

    let answer = listener.post("/v1/logs", &[], &body());
    answer.assert_refused(503);

    let totals = listener.stop_json();
    assert_eq!(totals["bodies"], 0);
    assert_eq!(totals["failed"], 1);
    assert_eq!(totals["refused"], 0);
    let error = totals["last_error"].as_str().expect("an error line");
    assert!(
        error.starts_with("a delivery of events cannot be received"),
        "{error}"
    );
    assert!(!error.contains('\n'), "{error}");
}

#[cfg(unix)]
#[test]
fn sigterm_stops_it_with_exit_0_and_the_totals_as_text() {
    let mut listener = Listener::start("stop_text", false);
    listener.post("/v1/logs", &[], &body()).assert_received();
    listener.post("/v1/logs", &[], &body()).assert_received();
    listener.signal("TERM");

    let (code, rest) = listener.finish();
    assert_eq!(code, Some(0));
    let lines: Vec<&str> = rest.lines().collect();
    assert_eq!(
        lines,
        [
            format!("ledger: {} (from argument)", listener.ledger.display()).as_str(),
            "bodies taken in by the ledger: 2",
            "bodies the ledger could not take: 0",
            "requests refused: 0",
            "stored: 3",
            "already there: 3",
            "differing: 0",
            "events not about a call: 12 of other kinds, 0 without a call key",
            "unreadable inputs met: 0",
            "open connections: waited for",
        ]
    );
}

#[cfg(unix)]
#[test]
fn sigterm_stops_it_with_exit_0_and_one_json_document_of_totals() {
    let mut listener = Listener::start("stop_json", true);
    listener.post("/v1/logs", &[], &body()).assert_received();
    let totals = listener.stop_json();
    assert_eq!(totals["v"], 1);
    assert_eq!(totals["ledger"]["from"], "argument");
    assert_eq!(totals["bodies"], 1);
    assert_eq!(totals["failed"], 0);
    assert_eq!(totals["refused"], 0);
    assert_eq!(totals["stored"], CALLS);
    assert_eq!(totals["already_there"], 0);
    assert_eq!(totals["differing"], 0);
    assert_eq!(totals["events_not_about_a_call"]["other_kinds"], 6);
    assert_eq!(totals["events_not_about_a_call"]["without_call_key"], 0);
    assert_eq!(totals["unreadable"], 0);
    assert_eq!(totals["last_error"], Value::Null);
    assert_eq!(totals["cut_short"], false);
}

#[cfg(unix)]
#[test]
fn sigint_stops_it_with_exit_0_too() {
    let mut listener = Listener::start("stop_int", false);
    listener.signal("INT");
    let (code, rest) = listener.finish();
    assert_eq!(code, Some(0));
    assert!(rest.contains("bodies taken in by the ledger: 0"), "{rest}");
}

#[cfg(unix)]
#[test]
fn a_second_signal_ends_the_wait_for_a_connection_that_stays_open() {
    let mut listener = Listener::start("second_signal", true);
    // A request that is never finished: its head is not complete.
    let mut open = TcpStream::connect(("127.0.0.1", listener.port)).expect("connects");
    open.write_all(b"POST /v1/logs HTTP/1.1\r\nHost: 127.0.0.1\r\n")
        .expect("a part of a head is sent");

    // Signals are sent until it ends: a second one that arrives after the
    // first was taken ends the wait, and one that does not cannot be told
    // apart from the first, so none is counted. The watchdog bounds the loop.
    while listener
        .child
        .try_wait()
        .expect("the state is read")
        .is_none()
    {
        signal_process(listener.child.id(), "TERM");
    }
    let (code, rest) = listener.finish();
    assert_eq!(code, Some(0), "{rest}");
    let totals: Value = serde_json::from_str(&rest).expect("one JSON document");
    assert!(totals["cut_short"].is_boolean(), "{rest}");
    drop(open);
}

#[test]
fn a_port_that_is_taken_is_exit_2_with_one_line_on_standard_error() {
    let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port is free");
    let port = taken.local_addr().expect("an address").port().to_string();
    let ledger = fresh_dir("taken");
    let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .arg("--ledger")
        .arg(&ledger)
        .args(["listen", "--port", &port])
        .env_remove("TOKENPROBE_LEDGER")
        .output()
        .expect("the program runs");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("text");
    assert!(stderr.starts_with("tokenprobe: 127.0.0.1:"), "{stderr}");
    assert_eq!(stderr.matches('\n').count(), 1, "{stderr:?}");
}
