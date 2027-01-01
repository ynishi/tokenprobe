//! Who listens at a port: what `listen` answers to [`PATH`], and the asking of it by `hook` and by
//! `setup install`, so that a user learns that nothing receives the events.
//!
//! ```text
//! listen   GET /v1/who ─> the name of the program, the digest of the place of its store
//! hook, setup install ─> ask, within WAIT ─┬─ the same store ─> Ours: nothing to say
//!                                          ├─ another answer ─> Another ┐
//!                                          └─ none in time ───> Nobody  ┴─> notice
//! ```
//!
//! `setup install` asks again for a while when no one answers: a `listen` that was just started does
//! not have its port yet. `hook` asks once, since a message of the user waits for it.
//!
//! This and [`send`] are the connections tokenprobe makes by itself, to this machine's loopback
//! address and the port of `listen` alone. The asking holds the path above, the address and nothing
//! else; the hooks make it at each message of Claude Code, and it ends when they are taken out
//! (`setup uninstall`). [`send`] is what the hooks of Codex send of a place, before a tool call and at
//! the end of a run: ids and a directory, or the name of a member the hook lacks.
//!
//! The place of the store is told by its digest, since a path names the user.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// Where it is asked.
pub(super) const PATH: &str = "/v1/who";
/// The longest an answer is waited for, from the start of the connection to its end: a message of
/// the user waits as long.
const WAIT: Duration = Duration::from_millis(300);
/// The longest [`send`] takes.
const SEND_WAIT: Duration = Duration::from_secs(1);
/// How long [`awaited`] asks again while no one answers.
const START: Duration = Duration::from_secs(3);
/// How long it waits before it asks again.
const AGAIN: Duration = Duration::from_millis(100);
/// The most bytes of an answer that are read: many more than that of `listen` has.
const MOST: usize = 4096;
/// The name of the program that answers.
const PROGRAM: &str = "tokenprobe";

/// What `listen` says of itself.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Who {
    program: String,
    /// The digest of the place of the store it keeps the events in.
    store: String,
}

impl Who {
    /// The one that keeps in this store.
    pub(super) fn of(store: &Path) -> Who {
        let place = place_of(store);
        let digest = Sha256::digest(place.as_os_str().as_encoded_bytes());
        Who {
            program: PROGRAM.to_string(),
            store: digest.iter().map(|byte| format!("{byte:02x}")).collect(),
        }
    }
}

/// The place whichever way it is named: over its links when it is there.
fn place_of(store: &Path) -> PathBuf {
    let absolute = || std::path::absolute(store).ok();
    let place = store.canonicalize().ok().or_else(absolute);
    place.unwrap_or_else(|| store.to_path_buf())
}

/// Who answers at a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answered {
    /// `listen`, for the same store.
    Ours,
    /// Something else, or `listen` for another store.
    Another,
    /// No one, or not in time.
    Nobody,
}

/// Asks who listens at this port.
pub fn ask(port: u16, store: &Path) -> Answered {
    match answer_at(port) {
        // That it is not reached, for whatever reason, is what is told.
        Err(_) => Answered::Nobody,
        Ok(answer) if who_in(&answer) == Some(Who::of(store)) => Answered::Ours,
        Ok(_) => Answered::Another,
    }
}

/// Asks who listens at this port, and again while no one does: a `listen` that was just started is
/// waited for.
pub fn awaited(port: u16, store: &Path) -> Answered {
    let until = Instant::now() + START;
    loop {
        let answered = ask(port, store);
        if answered != Answered::Nobody || Instant::now() + AGAIN >= until {
            return answered;
        }
        thread::sleep(AGAIN);
    }
}

/// What to tell the user of an answer: what is lost meanwhile, and what to run. None when all is
/// well. `line` is the program and its ledger, as a shell takes them.
pub fn notice(answered: Answered, port: u16, line: &str) -> Option<String> {
    let lost = "What the work costs and what each call is for come with the events alone, and \
                those sent meanwhile do not come again.";
    let start = format!("{line} listen --port {port}");
    match answered {
        Answered::Ours => None,
        Answered::Nobody => Some(format!(
            "`listen` does not answer at port {port}, so nothing receives the events. {lost} \
             Start it, and leave it running: {start}"
        )),
        Answered::Another => Some(format!(
            "what answers at port {port} is not `listen` for this ledger, so this ledger does not \
             receive the events. {lost} Stop that one, then start this, and leave it running: \
             {start}"
        )),
    }
}

/// Sends a body in JSON to a path of the `listen` at this port, and waits for its answer, within
/// [`SEND_WAIT`] in all: what runs a hook waits as long. An error when it was not taken.
pub fn send(port: u16, path: &str, body: &[u8]) -> io::Result<()> {
    let answer = exchange(port, SEND_WAIT, |address| {
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        [head.as_bytes(), body].concat()
    })?;
    if status_of(&answer) == Some("200") {
        Ok(())
    } else {
        Err(io::Error::other("what answers at the port did not take it"))
    }
}

/// The status an answer of HTTP begins with.
fn status_of(answer: &[u8]) -> Option<&str> {
    let line = answer.split(|byte| *byte == b'\r').next()?;
    std::str::from_utf8(line).ok()?.split(' ').nth(1)
}

/// The whole answer, as it comes.
fn answer_at(port: u16) -> io::Result<Vec<u8>> {
    exchange(port, WAIT, |address| {
        format!("GET {PATH} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n").into_bytes()
    })
}

/// One request to a port of this machine and its answer, within `wait` from the start of the
/// connection to its end.
fn exchange(
    port: u16,
    wait: Duration,
    request: impl FnOnce(SocketAddr) -> Vec<u8>,
) -> io::Result<Vec<u8>> {
    let until = Instant::now() + wait;
    let left = || match until.saturating_duration_since(Instant::now()) {
        Duration::ZERO => Err(io::Error::from(io::ErrorKind::TimedOut)),
        left => Ok(left),
    };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, left()?)?;
    stream.set_write_timeout(Some(left()?))?;
    stream.write_all(&request(address))?;
    let mut answer = Vec::new();
    let mut part = [0; 512];
    while answer.len() < MOST {
        stream.set_read_timeout(Some(left()?))?;
        match stream.read(&mut part)? {
            0 => break,
            read => answer.extend_from_slice(&part[..read]),
        }
    }
    Ok(answer)
}

/// Who an answer of HTTP names; none when it is no answer of `listen`.
fn who_in(answer: &[u8]) -> Option<Who> {
    let text = std::str::from_utf8(answer).ok()?;
    let (head, body) = text.split_once("\r\n\r\n")?;
    let status = head.split(' ').nth(1)?;
    (status == "200")
        .then(|| serde_json::from_str(body).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// What is made of one connection that is answered with this.
    fn asked_of(answer: Option<String>) -> Answered {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let answering = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a connection");
            let mut read = [0; 512];
            let _ = stream.read(&mut read);
            match answer {
                Some(answer) => {
                    let _ = stream.write_all(answer.as_bytes());
                }
                None => thread::sleep(WAIT * 2),
            }
        });
        let answered = ask(port, Path::new("/srv/ledger.store"));
        answering.join().expect("it answered");
        answered
    }

    fn said(who: &Who) -> String {
        let body = serde_json::to_string(who).expect("JSON");
        format!("HTTP/1.1 200 OK\r\n\r\n{body}")
    }

    #[test]
    fn it_is_ours_only_with_the_name_and_the_store() {
        let ours = Who::of(Path::new("/srv/ledger.store"));
        assert_eq!(asked_of(Some(said(&ours))), Answered::Ours);
        let other = Who::of(Path::new("/srv/other.store"));
        assert_eq!(asked_of(Some(said(&other))), Answered::Another);
        let named = Who {
            program: "another".to_string(),
            ..Who::of(Path::new("/srv/ledger.store"))
        };
        assert_eq!(asked_of(Some(said(&named))), Answered::Another);
        // As an earlier version answers, which does not know the path.
        let unknown = "HTTP/1.1 404 Not Found\r\n\r\n".to_string();
        assert_eq!(asked_of(Some(unknown)), Answered::Another);
        assert_eq!(asked_of(None), Answered::Nobody);
    }

    /// A port no one listens at.
    fn free() -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        listener.local_addr().expect("an address").port()
    }

    #[test]
    fn one_that_listens_a_little_later_is_waited_for() {
        let port = free();
        let store = Path::new("/srv/ledger.store");
        let starting = thread::spawn(move || {
            thread::sleep(AGAIN * 5);
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("the port");
            let (mut stream, _) = listener.accept().expect("a connection");
            let mut read = [0; 512];
            let _ = stream.read(&mut read);
            let ours = said(&Who::of(Path::new("/srv/ledger.store")));
            stream.write_all(ours.as_bytes()).expect("answered");
        });
        assert_eq!(ask(port, store), Answered::Nobody);
        assert_eq!(awaited(port, store), Answered::Ours);
        starting.join().expect("it answered");
    }

    #[test]
    fn it_is_no_one_when_none_comes() {
        let store = Path::new("/srv/ledger.store");
        assert_eq!(awaited(free(), store), Answered::Nobody);
    }

    #[test]
    fn a_notice_names_the_loss_and_the_command_and_there_is_none_for_our_own() {
        assert_eq!(notice(Answered::Ours, 1, "tokenprobe"), None);
        for answered in [Answered::Another, Answered::Nobody] {
            let said = notice(answered, 1, "tokenprobe --ledger /srv/l").expect("a notice");
            assert!(said.contains("do not come again"), "{said}");
            assert!(
                said.ends_with(": tokenprobe --ledger /srv/l listen --port 1"),
                "{said}"
            );
        }
    }

    #[test]
    fn a_path_is_told_by_its_digest_alone() {
        let who = serde_json::to_string(&Who::of(Path::new("/srv/secret.store"))).expect("JSON");
        assert!(!who.contains("secret") && !who.contains("srv"), "{who}");
    }
}
