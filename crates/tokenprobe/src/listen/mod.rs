//! `listen`: receives the events Claude Code and the Antigravity CLI send while they work, at this
//! machine's loopback address alone, and keeps the calls they tell of and which call, or which run,
//! asked for which tool call. After each of Claude Code it reads on in the session records of that
//! session. So a label an agent gives through `mcp` while the session runs is on the rows with no
//! import (ADR-170), and so is what the records alone say (ADR-182). No record of the Antigravity
//! CLI is read (ADR-187).
//!
//! ```text
//! a connection ─> headers of a request, within HEAD_WAIT of their first bytes ─> what is asked for
//!                    └─ closed, and counted
//! POST /v1/logs ─> guard ─> body, at most MAX_BODY, within BODY_WAIT ─> keeper ─> kept ─> received
//!                    └─ refused        └─ refused                          └─ not kept: sent again
//! what is kept, in the event log ─> taker ─> the calls, the subagents
//! the session of what is kept ─> follower ─> records: what was added to them ─> the same
//! POST /v1/metrics ─> guard ─> body, as of the logs ─> received, not read
//! POST /v1/hooks/claude-code ─┬─> guard ─> body, as of the logs ─> what it says
//! POST /v1/hooks/codex ───────┤
//! POST /v1/hooks/antigravity ─┘
//!      ├─ a hook that says nothing, or one that cannot be read ─> counted if it cannot ─> received
//!      ├─ of a place: the branch of its directory (git), the repositories (the settings)
//!      │        ─> keeper, as above
//!      └─ what a tool call ties of a subagent ─> keeper, as above
//! GET /v1/who ─> where it comes from alone is guarded ─> which program, and for which store
//! SIGINT | SIGTERM ─> no more requests; what was handed to the keeper is finished
//! ```
//!
//! Which agent's a request is, its path says: there is a path for the hooks of each
//! ([`Hooked::place_path`]). Claude Code sends the input of its hook there; of Codex the command
//! `hook` sends the ids and the directory of it, and of the Antigravity CLI those and the number of a
//! step, or the ids that a tool call ties; or the name of the member a hook lacks. That of the log
//! export is one: whose each part of a delivery is, what it holds says
//! ([`crate::adapters::decode_logs`]).
//!
//! After an update it goes over to the new program by itself (ADR-169, ADR-183):
//!
//! ```text
//! the socket: handed on to it, or bound; it is held to the end
//!  ┌─> the store is read ─> a runtime and the keeper ─> receiving ─> both ended ─> the counts written
//!  │     ├─ SIGINT | SIGTERM ─> the end
//!  │     └─ another program is at the path of this one, and passed its check
//!  │          ─> no more connections ─> what came is answered, within GRACE ─> both ended, as above
//!  │               ─> put in the place of this one, in the same process and with the socket
//!  └──────────────────────┴─ it cannot be, or another is there by now: this one goes on
//! ```
//!
//! While it receives, a thread of its own looks for such an update once a day
//! ([`update`]).
//!
//! | module | holds |
//! |---|---|
//! | `follower` | the thread that reads on, through `crate::records`, in the session records of the sessions something came of, and at the start in each record of each agent that changed |
//! | `handed` | the socket that is handed from one program to the next |
//! | `head` | the wait for the headers of a request |
//! | `keeper` | the one thread that keeps what is received, in the event log, and counts it |
//! | `program` | the path this program was started by, and the going over to another put there |
//! | `taker` | the thread that takes it from there into the calls and the subagents |
//! | `who` | who listens at a port, as it is answered and asked |
//!
//! What always holds:
//!
//! - A page of a browser on this machine gets nothing in: a request with an `Origin`, for another
//!   host than this address and port, or that is to be kept and is not plain JSON is refused.
//! - A connection that sends nothing stays open. One that sends a part of the headers of a request
//!   and no more is closed after [`HEAD_WAIT`]. What is measured are the headers that begin to
//!   arrive while a request is waited for, not what came in behind the request before it.
//! - A delivery is answered as received when what could be read of it is in the event log, which is
//!   before it is in the calls. A command that reads those takes in what waits first. A record that
//!   cannot be read is counted and its reason written, since it would be no better when sent again.
//! - A delivery cut off by the stop was not answered; sent again, what was kept of it adds nothing.
//! - Every refusal is counted by its reason. A reason is written when it first comes and, with its
//!   count, when the command stops.
//! - No delivery waits for a process that writes the calls, such as an import, and none for a session
//!   record.
//! - What is said of a session record names no path of it, and none is kept.
//! - The answer to a hook tells the agent nothing. A hook is not sent again: one that is not kept is
//!   counted among the deliveries that were not, and its place is left to the record.
//! - The directory a hook names is used to ask for the branch and to name the repository, and is not
//!   kept (ADR-180).
//! - The stop ends: an append to the event log waits for its lock for [`LOCK_WAIT`] at most, and a
//!   delivery that waited that long behind others is not kept; events are sent again. Then what
//!   waits in the event log is taken in for as long at most; what was begun by then is finished, and
//!   the rest stays there for the next start. A session record that is being read is left at the next
//!   line, and read again after the next start; what one tells and was begun to be taken in waits for
//!   as long at most, too, at the same time.
//! - That what it says cannot be written is no reason to stop receiving.
//! - The counts said at the stop are of two kinds. Those of what was received are of the deliveries,
//!   added up. Those of the calls that are new, held or differ, and of the tool calls that are newly
//!   tied, are of what this `listen` took in itself: deliveries that gathered are taken in as one,
//!   what another command took in first is not among them, and a call that an older ledger holds
//!   counts as new while that ledger is still being taken in. They are written too before another
//!   program goes on, which begins its own. Those of the session records stand apart: what was not
//!   used of each record is counted as it was read last, and a call that differs once.
//! - While one program follows another the socket stays open: connections made meanwhile wait, and
//!   the new program answers them. The process, its arguments and its port stay the same.
//! - Before another program goes on, a request that came is answered, unless that takes longer than
//!   [`GRACE`]. A connection that has its answer is closed, and so is one that sent nothing yet. A
//!   sender that sends its next request on it at that very moment sees it closed with no answer: that
//!   one was not received.
//! - A stop that is asked for before the change is a stop, and no other program goes on. One that
//!   comes in the short moment between the last look for it and the change itself is lost, and has to
//!   be asked for again. A service manager ends the process by force when it waited long enough.
//! - A socket that is handed on by a service manager is used in place of `--port`, if it is at the
//!   loopback address of this machine; with any other `listen` does not start.
//!
//! [`LOCK_WAIT`]: crate::system::LOCK_WAIT

mod follower;
#[cfg(unix)]
mod handed;
mod head;
mod keeper;
pub mod program;
mod taker;
pub mod who;

use std::collections::BTreeSet;
use std::error::Error;
use std::future::{pending, poll_fn};
use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::task::Poll;
use std::thread;
use std::time::{Duration, Instant};

use crate::adapters::shared::hook::FromHook;
use crate::adapters::shared::repos::Repos;
use crate::adapters::{Agent, Hooked};
use crate::records;
use crate::store::Store;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tokenprobe_core::app::stopped::Stopped;
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::ports::{CallRepository, SubagentRepository};
use tokio::net::TcpListener;

use self::head::{Head, Heads};
use self::keeper::{Counts, Message};
use self::program::{Followed, Identity};
use self::who::Who;
use crate::{branch, system, update};

/// The port an exporter of OTLP over HTTP sends to when it is given none.
pub const PORT: u16 = 4318;
/// The longest body taken in, in bytes.
const MAX_BODY: usize = 4 * 1024 * 1024;
/// The longest the body of a request is waited for.
const BODY_WAIT: Duration = Duration::from_secs(10);
/// The longest the headers of a request are waited for, once they began to arrive.
const HEAD_WAIT: Duration = Duration::from_secs(10);
/// How long after a look the program at the path of this one is looked at again.
const LOOK: Duration = Duration::from_secs(5);
/// The longest another program is given for its check: it can wait for others that write.
const CHECK_WAIT: Duration = Duration::from_secs(60);
/// How long a program that failed its check is left alone. A reason that passes is mostly over soon,
/// and a program that cannot work costs next to nothing when it is tried once an hour.
const AGAIN: Again = Again {
    first: Duration::from_secs(60),
    longest: Duration::from_secs(60 * 60),
};
/// The longest the requests that came are answered before another program goes on: the headers and
/// the body of one, then its turn behind the deliveries before it, and its own append to the event
/// log; of a hook of a place also the wait for git. What is taken into the calls after that keeps no
/// request waiting.
const GRACE: Duration = HEAD_WAIT
    .saturating_add(BODY_WAIT)
    .saturating_add(branch::WAIT)
    .saturating_add(system::LOCK_WAIT.saturating_mul(2));

/// How long a program that failed its check is left alone: after the first time, and at most. It is
/// twice as long each time.
#[derive(Clone, Copy)]
#[cfg_attr(
    windows,
    expect(dead_code, reason = "no other program is looked for there")
)]
struct Again {
    first: Duration,
    longest: Duration,
}

/// How long is waited for what.
#[derive(Clone, Copy)]
struct Waits {
    head: Duration,
    look: Duration,
    check: Duration,
    again: Again,
    grace: Duration,
}

const WAITS: Waits = Waits {
    head: HEAD_WAIT,
    look: LOOK,
    check: CHECK_WAIT,
    again: AGAIN,
    grace: GRACE,
};

/// Why a request was refused.
#[derive(Clone, Copy)]
enum Refusal {
    Origin,
    Host,
    NotJson,
    Encoded,
    TooLong,
    Stalled,
    Broken,
    StalledHead,
}

impl Refusal {
    /// Every one, each at the place its number names.
    const ALL: [Refusal; 8] = [
        Refusal::Origin,
        Refusal::Host,
        Refusal::NotJson,
        Refusal::Encoded,
        Refusal::TooLong,
        Refusal::Stalled,
        Refusal::Broken,
        Refusal::StalledHead,
    ];

    fn why(self) -> &'static str {
        match self {
            Refusal::Origin => "an Origin, which a page of a browser sends",
            Refusal::Host => "another host than this address and port",
            Refusal::NotJson => "a content type other than application/json",
            Refusal::Encoded => "an encoded body",
            Refusal::TooLong => "a body that is too long",
            Refusal::Stalled => "a body that did not arrive in time",
            Refusal::Broken => "a body that could not be received",
            Refusal::StalledHead => "headers that did not arrive in time",
        }
    }

    fn status(self) -> StatusCode {
        match self {
            Refusal::Origin | Refusal::Host => StatusCode::FORBIDDEN,
            Refusal::NotJson | Refusal::Encoded => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Refusal::TooLong => StatusCode::PAYLOAD_TOO_LARGE,
            Refusal::Stalled | Refusal::StalledHead => StatusCode::REQUEST_TIMEOUT,
            Refusal::Broken => StatusCode::BAD_REQUEST,
        }
    }
}

/// The address listened on, as the setting of Claude Code writes it.
pub fn endpoint(port: u16) -> String {
    format!("http://{}:{port}", Ipv4Addr::LOCALHOST)
}

/// What every request is answered with.
struct Shared {
    /// To the thread that keeps what is received.
    keeper: Sender<Message>,
    /// The place of the store.
    store: PathBuf,
    port: u16,
}

impl Shared {
    /// Has a refused request counted.
    fn refuse(&self, why: Refusal) -> StatusCode {
        // Without a keeper no delivery is kept either, and the stop says that it is gone.
        let _ = self.keeper.send(Message::Refused(why));
        why.status()
    }

    /// Hands over a delivery that came at `since`, and waits for whether it is kept.
    fn keep(&self, body: Bytes, since: Instant) -> bool {
        let (kept, is_kept) = mpsc::channel();
        let delivery = Message::Delivery { body, since, kept };
        self.keeper.send(delivery).is_ok() && is_kept.recv().unwrap_or(false)
    }

    /// Takes what a hook says. Of a place it looks there and hands over what is seen, and what a tool
    /// call ties is handed over as it is. Whether the hook is answered as received: one that says
    /// nothing is, and one that cannot be read, which would be no better when sent again. A place
    /// waits for git and reads the settings.
    fn hook(&self, from: Hooked, body: &[u8]) -> bool {
        let noticed = match from.notice(body) {
            Ok(Some(FromHook::Place(noticed))) => noticed,
            Ok(Some(FromHook::Tie(subagent))) => return self.tie(from, subagent),
            Ok(None) => return true,
            Err(_) => {
                // Without a keeper the stop says that it is gone.
                let _ = self.keeper.send(Message::UnreadHook);
                return true;
            }
        };
        let branch = branch::at(noticed.directory());
        // Read at each hook, so that a correction counts from the next one.
        let (repos, no_repos) = match system::repos() {
            Ok(repos) => (repos, None),
            Err(why) => (Repos::default(), Some(why)),
        };
        let mut unused = 0;
        let sighting = Box::new(noticed.sighting(branch, &repos, &mut unused));
        let (kept, is_kept) = mpsc::channel();
        let place = Message::Place {
            from: from.agent(),
            sighting,
            unused,
            no_repos,
            since: Instant::now(),
            kept,
        };
        self.keeper.send(place).is_ok() && is_kept.recv().unwrap_or(false)
    }

    /// Hands over what a tool call ties of a subagent, and waits for whether it is kept.
    fn tie(&self, from: Hooked, subagent: Box<Subagent>) -> bool {
        let (kept, is_kept) = mpsc::channel();
        let tie = Message::Tie {
            from: from.agent(),
            subagent,
            since: Instant::now(),
            kept,
        };
        self.keeper.send(tie).is_ok() && is_kept.recv().unwrap_or(false)
    }
}

/// Says something to who watches the command; that no one does is no reason to stop.
fn say(text: &str) {
    let _ = writeln!(io::stderr(), "tokenprobe: {text}");
}

/// Receives until it is stopped, or another program goes on in its place.
pub fn run(ledger: &Path, port: u16) -> Result<(), Box<dyn Error>> {
    // Before there is a thread: this changes the environment.
    #[cfg(unix)]
    let handed = handed::taken()?;
    #[cfg(windows)]
    let handed = None;
    let stopping = Stopping::marked()?;
    let mut followed = Followed::from_start();
    // A store that cannot be read is said now, and not with the first call.
    let mut store = prepared(ledger)?;
    // It is held to the end, so that no connection is refused while one program follows another.
    let listener = match handed {
        Some(listener) => listener,
        None => bound(port)?,
    };
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    say_listening(port);
    update::begin(ledger, Some(say));
    loop {
        let ended = received(store, &listener, port, &stopping, followed.as_mut())?;
        match ended {
            Ended::Stopped => return Ok(()),
            Ended::Replaced(_) if stopping.is_asked() => return Ok(()),
            Ended::Replaced(by) => {
                followed = followed.and_then(|followed| followed.put_in_place(by, &listener));
            }
        }
        // It is still this program: it goes on with the same socket. A ledger that cannot be read by
        // now ends nothing: what comes is not kept, and events are sent again.
        store = system::store(ledger);
    }
}

/// Looks whether `listen` could start for a ledger. It receives nothing, and looks at no port.
pub fn check(ledger: &Path) -> Result<(), Box<dyn Error>> {
    prepared(ledger)?;
    Ok(())
}

/// The store of a ledger, once what `listen` needs of it was read.
fn prepared(ledger: &Path) -> Result<Store, Box<dyn Error>> {
    let store = system::store(ledger);
    opened(&store)?;
    Ok(store)
}

fn bound(port: u16) -> Result<std::net::TcpListener, String> {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|error| {
        format!("port {port} cannot be listened on: {error}; choose another with --port")
    })
}

fn say_listening(port: u16) {
    let mut out = io::stdout();
    let listening = format!("listening on {}", endpoint(port));
    if writeln!(out, "{listening}")
        .and_then(|()| out.flush())
        .is_err()
    {
        say(&listening);
    }
}

/// Receives until it is stopped or another program is to go on, and writes what was received.
fn received(
    store: Store,
    listener: &std::net::TcpListener,
    port: u16,
    stopping: &Stopping,
    followed: Option<&mut Followed>,
) -> Result<Ended, Box<dyn Error>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let place = store.path().to_path_buf();
    let records = records::here();
    let (to, from) = mpsc::channel();
    let keeper = thread::spawn(move || keeper::run(store, records, &from));
    let shared = Arc::new(Shared {
        keeper: to,
        store: place,
        port,
    });
    let served = runtime.block_on(serve(listener, shared, WAITS, stopping, followed));
    // This waits for the deliveries that were handed over, and leaves no one to hand over more.
    drop(runtime);
    let counts = keeper.join();
    let ended = served?;
    let counts = counts.map_err(|_| "what keeps the events ended before its time")?;
    for why in Refusal::ALL {
        let count = counts.received.refused[why as usize];
        if count > 0 {
            say(&format!("requests refused for {}: {count}", why.why()));
        }
    }
    // What was received is kept whether or not this is read.
    let _ = summary(&counts, &mut io::stdout().lock());
    Ok(ended)
}

/// Connects to the databases that `listen` writes to, where they are there.
fn opened(store: &Store) -> Result<(), Box<dyn Error>> {
    let of_calls = store.calls().held(&BTreeSet::new());
    of_calls.map_err(Stopped::from)?;
    let of_subagents = store.subagents().of_sessions(&BTreeSet::new());
    of_subagents.map_err(Stopped::from)?;
    store.received().check()?;
    Ok(())
}

/// What was taken in here and what was received, as it is written at the stop.
fn summary(counts: &Counts, out: &mut impl Write) -> io::Result<()> {
    let Counts {
        received: tally,
        taken,
        ended,
        followed,
    } = counts;
    let calls = &taken.calls;
    writeln!(
        out,
        "calls: {} new, {} held from the records, {} held already, {} held from another event",
        calls.new, calls.joined, calls.same, calls.again
    )?;
    writeln!(
        out,
        "of the calls added, those on which what was received differs: {}",
        calls.differing
    )?;
    writeln!(
        out,
        "tool calls tied to the calls that asked for them: {} new",
        taken.tied
    )?;
    let waiting = ended
        .waiting()
        .map_or("not known".to_string(), |count| count.to_string());
    writeln!(
        out,
        "deliveries received and not taken in yet, left for later: {waiting}"
    )?;
    writeln!(
        out,
        "received: {} calls told of, {} tool calls told of with the call that asked for them",
        tally.calls, tally.tool_calls
    )?;
    writeln!(
        out,
        "tool calls told of with the run that asked for them: {}",
        tally.asked_by_runs
    )?;
    writeln!(out, "calls without an id, not kept: {}", tally.without_id)?;
    writeln!(
        out,
        "results of tool calls that tied nothing: {}",
        tally.untied
    )?;
    writeln!(out, "records that could not be read: {}", tally.unreadable)?;
    writeln!(out, "deliveries that were not kept: {}", tally.failed)?;
    for (what, count) in [
        ("places seen", tally.places),
        ("hooks that could not be read", tally.unread_hooks),
        (
            "places whose branch git could not be asked",
            tally.branches_unsaid,
        ),
        (
            "names of worktrees that could not be used",
            tally.unused_worktrees,
        ),
    ] {
        writeln!(out, "{what}: {count}")?;
    }
    // Of the agents one alone has hooks that tell this.
    if tally.ties > 0 {
        writeln!(
            out,
            "tool calls that started a subagent or sent one a message, as hooks told: {}",
            tally.ties
        )?;
    }
    let unused = tally.unused;
    for (what, count) in [
        ("subagent names", unused.agent_names),
        ("message addressees", unused.addressees),
        ("reported costs", unused.costs),
        ("purposes", unused.purposes),
        ("prompts", unused.ways),
    ] {
        writeln!(out, "{what} that could not be used: {count}")?;
    }
    for why in Refusal::ALL {
        let count = tally.refused[why as usize];
        writeln!(out, "requests refused for {}: {count}", why.why())?;
    }
    of_records(followed, out)
}

/// What came of the session records, as it is written at the stop.
fn of_records(followed: &follower::Tally, out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "calls the session records told of: {} new, {} held from the events",
        followed.new, followed.joined
    )?;
    writeln!(
        out,
        "calls they told something new of, on which what was received differs: {}",
        followed.differing()
    )?;
    writeln!(out, "session records read: {}", followed.records())?;
    let read = followed.as_read();
    let lines = [
        ("lines that could not be read", read.unread),
        (
            "records whose last line was still being written",
            read.unfinished,
        ),
    ];
    let all = lines
        .into_iter()
        .chain(read.no_calls())
        .chain(read.left_out())
        .chain(read.beside.each());
    for (what, count) in all {
        writeln!(out, "  {what}: {count}")?;
    }
    writeln!(
        out,
        "ids of subagents that could not be used, their records not read: {}",
        followed.unusable()
    )?;
    writeln!(
        out,
        "records of subagents that wait for their meta file: {}",
        followed.without_meta()
    )?;
    writeln!(
        out,
        "sessions something came of and no record was found of: {}",
        followed.without_record()
    )
}

/// Why it receives no more.
enum Ended {
    /// It was told to stop.
    Stopped,
    /// Another program is at the path of this one, and passed its check: the one told apart so.
    Replaced(Identity),
}

/// Answers what comes to the socket until it is told to stop, or another program is to go on. For
/// that one the requests that came are answered first; a stop cuts them off, also then.
async fn serve(
    listener: &std::net::TcpListener,
    shared: Arc<Shared>,
    waits: Waits,
    stopping: &Stopping,
    followed: Option<&mut Followed>,
) -> Result<Ended, Box<dyn Error>> {
    let mut stop = Stop::installed()?;
    // One that came before that is told by its mark alone.
    if stopping.is_asked() {
        return Ok(Ended::Stopped);
    }
    let listener = TcpListener::from_std(listener.try_clone()?)?;
    // A task with nothing to do: its end is the sign to take no more connections.
    let staying = tokio::spawn(pending::<()>());
    let leave = staying.abort_handle();
    let leaving = async move {
        let _ = staying.await;
    };
    let mut serving = tokio::spawn(receive(listener, shared, waits.head, leaving));
    let replacement = async {
        match followed {
            Some(followed) => {
                followed
                    .replacement(waits.look, waits.check, waits.again)
                    .await
            }
            None => pending().await,
        }
    };
    let ended = match unless_stopped(&mut stop, replacement).await {
        None => Ended::Stopped,
        Some(by) => {
            leave.abort();
            let answered = tokio::time::timeout(waits.grace, &mut serving);
            match unless_stopped(&mut stop, answered).await {
                None => Ended::Stopped,
                // What is not answered in time is cut off as at a stop.
                Some(_) => Ended::Replaced(by),
            }
        }
    };
    serving.abort();
    Ok(ended)
}

/// What `work` comes to; none when the stop is asked for before.
async fn unless_stopped<T>(stop: &mut Stop, work: impl Future<Output = T>) -> Option<T> {
    let mut asked = pin!(stop.asked());
    let mut work = pin!(work);
    poll_fn(|context| {
        if asked.as_mut().poll(context).is_ready() {
            return Poll::Ready(None);
        }
        work.as_mut().poll(context).map(Some)
    })
    .await
}

/// Answers what comes to `listener`, waiting `head_wait` for the headers of a request. Once `leaving`
/// is over it takes no more connections, and ends when the requests it has are answered.
async fn receive(
    listener: TcpListener,
    shared: Arc<Shared>,
    head_wait: Duration,
    leaving: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    let mut router = Router::new()
        .route("/v1/logs", post(logs))
        .route("/v1/metrics", post(metrics));
    for from in Agent::ALL.into_iter().filter_map(Agent::hooked) {
        let path = from.place_path();
        let of_places = move |state: State<Arc<Shared>>, guarded: Guarded, request: Request| {
            hooked(from, state, guarded, request)
        };
        router = router.route(path, post(of_places));
    }
    let router = router
        .route(who::PATH, get(who))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(head::served))
        .with_state(Arc::clone(&shared));
    let heads = Heads {
        listener,
        shared,
        wait: head_wait,
    };
    axum::serve(heads, router.into_make_service_with_connect_info::<Head>())
        .with_graceful_shutdown(leaving)
        .await
}

/// An answer in JSON.
fn json(body: impl IntoResponse) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// What the sender reads as received.
fn taken() -> Response {
    json("{}")
}

fn text(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

/// Refuses what a page of a browser sends, and what was meant for another host.
fn guard_origin(headers: &HeaderMap, port: u16) -> Result<(), Refusal> {
    let host = text(headers, header::HOST).map(str::to_ascii_lowercase);
    let ours = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if headers.contains_key(header::ORIGIN) {
        Err(Refusal::Origin)
    } else if !host.is_some_and(|host| ours.contains(&host)) {
        Err(Refusal::Host)
    } else {
        Ok(())
    }
}

/// Refuses what no exporter sends and a page of a browser could.
fn guard(headers: &HeaderMap, port: u16) -> Result<(), Refusal> {
    guard_origin(headers, port)?;
    let media = text(headers, header::CONTENT_TYPE).and_then(|value| value.split(';').next());
    let is_json = media.is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"));
    let mut encodings = headers.get_all(header::CONTENT_ENCODING).iter();
    let is_plain = encodings.all(|coding| coding.as_bytes().eq_ignore_ascii_case(b"identity"));
    if !is_json {
        Err(Refusal::NotJson)
    } else if !is_plain {
        Err(Refusal::Encoded)
    } else {
        Ok(())
    }
}

/// A request that passed the guard; it is checked before the body is read. One refused is answered
/// with its body unread, as is one for a path that is not there, and what comes of it later may be
/// taken for headers and the connection closed: it is not an exporter's.
struct Guarded;

impl FromRequestParts<Arc<Shared>> for Guarded {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        shared: &Arc<Shared>,
    ) -> Result<Guarded, StatusCode> {
        let guarded = guard(&parts.headers, shared.port).map(|()| Guarded);
        guarded.map_err(|why| shared.refuse(why))
    }
}

/// A request that brings nothing and passed the guard of where it comes from.
struct Asking;

impl FromRequestParts<Arc<Shared>> for Asking {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        shared: &Arc<Shared>,
    ) -> Result<Asking, StatusCode> {
        let guarded = guard_origin(&parts.headers, shared.port).map(|()| Asking);
        guarded.map_err(|why| shared.refuse(why))
    }
}

/// The body of a request, waited for and bounded.
async fn body_of(shared: &Arc<Shared>, request: Request) -> Result<Bytes, Refusal> {
    match tokio::time::timeout(BODY_WAIT, Bytes::from_request(request, shared)).await {
        Ok(Ok(body)) => Ok(body),
        Ok(Err(rejected)) if rejected.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            Err(Refusal::TooLong)
        }
        Ok(Err(_)) => Err(Refusal::Broken),
        Err(_) => Err(Refusal::Stalled),
    }
}

async fn logs(State(shared): State<Arc<Shared>>, _: Guarded, request: Request) -> Response {
    let body = match body_of(&shared, request).await {
        Ok(body) => body,
        Err(why) => return shared.refuse(why).into_response(),
    };
    let since = Instant::now();
    match tokio::task::spawn_blocking(move || shared.keep(body, since)).await {
        Ok(true) => taken(),
        Ok(false) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// A hook of `from`. The answer is that of what is received, and tells the agent nothing.
async fn hooked(
    from: Hooked,
    State(shared): State<Arc<Shared>>,
    _: Guarded,
    request: Request,
) -> Response {
    let body = match body_of(&shared, request).await {
        Ok(body) => body,
        Err(why) => return shared.refuse(why).into_response(),
    };
    match tokio::task::spawn_blocking(move || shared.hook(from, &body)).await {
        Ok(true) => taken(),
        Ok(false) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Metrics hold nothing that is used; they are answered so that they are not sent again. The body
/// is taken in first, so that what follows it on the connection is the next request.
async fn metrics(State(shared): State<Arc<Shared>>, _: Guarded, request: Request) -> Response {
    match body_of(&shared, request).await {
        Ok(_) => taken(),
        Err(why) => shared.refuse(why).into_response(),
    }
}

/// Which program this is, and for which store.
async fn who(State(shared): State<Arc<Shared>>, _: Asking) -> Response {
    match serde_json::to_string(&Who::of(&shared.store)) {
        Ok(who) => json(who),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Whether a signal to stop came, at any time since the start: [`Stop`] tells of those alone that
/// come while it is waited for.
struct Stopping(Arc<AtomicBool>);

impl Stopping {
    /// Has every signal that stops the command leave its mark from now on. It is never taken back.
    #[cfg(unix)]
    fn marked() -> io::Result<Stopping> {
        use signal_hook::consts::{SIGINT, SIGTERM};
        let asked = Arc::new(AtomicBool::new(false));
        for signal in [SIGTERM, SIGINT] {
            signal_hook::flag::register(signal, Arc::clone(&asked))?;
        }
        Ok(Stopping(asked))
    }

    /// No other program goes on in the place of this one here, so [`Stop`] tells of all.
    #[cfg(windows)]
    fn marked() -> io::Result<Stopping> {
        Ok(Stopping(Arc::new(AtomicBool::new(false))))
    }

    fn is_asked(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// The signals that stop the command.
#[cfg(unix)]
struct Stop([tokio::signal::unix::Signal; 2]);

#[cfg(unix)]
impl Stop {
    fn installed() -> io::Result<Stop> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Stop([
            signal(SignalKind::terminate())?,
            signal(SignalKind::interrupt())?,
        ]))
    }

    async fn asked(&mut self) {
        poll_fn(|context| {
            // All are polled, so that each wakes the task.
            let came = self
                .0
                .each_mut()
                .map(|signal| signal.poll_recv(context).is_ready());
            if came.contains(&true) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

/// The signal that stops the command.
#[cfg(windows)]
struct Stop(tokio::signal::windows::CtrlC);

#[cfg(windows)]
impl Stop {
    fn installed() -> io::Result<Stop> {
        Ok(Stop(tokio::signal::windows::ctrl_c()?))
    }

    async fn asked(&mut self) {
        let _ = poll_fn(|context| self.0.poll_recv(context)).await;
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read};
    use std::net::TcpStream;
    use std::thread::sleep;

    use super::*;
    use crate::adapters::Recorded;

    /// How long headers are waited for here.
    const WAIT: Duration = Duration::from_millis(500);
    /// A time well over it.
    const LONGER: Duration = Duration::from_millis(1500);
    /// Time enough for what was sent to be read by itself.
    const APART: Duration = Duration::from_millis(20);

    /// Receives while `send` sends to the port, and gives what was counted.
    fn listening(test: &str, send: impl FnOnce(u16) + Send + 'static) -> keeper::Tally {
        let name = format!("tokenprobe_listen_{test}_{}.jsonl", std::process::id());
        let store = system::store(&std::env::temp_dir().join(name));
        let place = store.path().to_path_buf();
        let _ = std::fs::remove_dir_all(&place);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (to, from) = mpsc::channel();
        // Nothing is there: the records of whoever runs the test are not read.
        let records =
            records::Records::below(Recorded::ClaudeCode, place.with_extension("records"));
        let keeper = thread::spawn(move || keeper::run(store, Ok(records), &from));
        let of_shared = place.clone();
        runtime.block_on(async {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let shared = Arc::new(Shared {
                keeper: to,
                store: of_shared,
                port,
            });
            let serving = tokio::spawn(receive(listener, shared, WAIT, pending()));
            tokio::task::spawn_blocking(move || send(port))
                .await
                .unwrap();
            serving.abort();
        });
        drop(runtime);
        let tally = keeper.join().unwrap().received;
        let _ = std::fs::remove_dir_all(&place);
        tally
    }

    fn connect(port: u16) -> BufReader<TcpStream> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        BufReader::new(stream)
    }

    fn send(stream: &mut BufReader<TcpStream>, text: &str) {
        stream.get_mut().write_all(text.as_bytes()).unwrap();
    }

    fn headers(port: u16, path: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
    }

    /// The status of the next answer, which is read whole.
    fn status(stream: &mut BufReader<TcpStream>) -> String {
        let mut line = String::new();
        stream.read_line(&mut line).unwrap();
        let status = line.split(' ').nth(1).unwrap().to_string();
        let mut length = 0;
        while line != "\r\n" {
            line.clear();
            assert!(stream.read_line(&mut line).unwrap() > 0, "{status}");
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        stream.read_exact(&mut vec![0; length]).unwrap();
        status
    }

    fn events() -> &'static str {
        include_str!("../../tests/fixtures/claude_code_events/two_prompts_events.json")
    }

    #[test]
    fn headers_that_stop_half_way_close_the_connection_while_others_are_received() {
        let tally = listening("stalled_head", |port| {
            let mut stalled = connect(port);
            send(&mut stalled, "POST /v1/logs HTTP/1.1\r\nHost:");
            let mut other = connect(port);
            send(&mut other, &headers(port, "/v1/logs", events()));
            send(&mut other, events());
            assert_eq!(status(&mut other), "200");
            let mut answer = Vec::new();
            stalled.read_to_end(&mut answer).unwrap();
            assert_eq!(answer, b"");
        });
        assert_eq!(tally.refused[Refusal::StalledHead as usize], 1);
        assert_eq!(tally.refused.iter().sum::<u64>(), 1);
        assert_eq!(tally.calls, 5);
    }

    #[test]
    fn headers_that_stop_half_way_after_an_answer_close_the_connection_too() {
        let tally = listening("stalled_later", |port| {
            let mut stream = connect(port);
            send(&mut stream, &headers(port, "/v1/metrics", "{}"));
            send(&mut stream, "{}");
            assert_eq!(status(&mut stream), "200");
            send(&mut stream, "POST /v1/logs HTTP/1.1\r\nHost:");
            let mut answer = Vec::new();
            stream.read_to_end(&mut answer).unwrap();
            assert_eq!(answer, b"");
        });
        assert_eq!(tally.refused[Refusal::StalledHead as usize], 1);
    }

    #[test]
    fn a_connection_stays_open_between_deliveries_further_apart_than_the_wait() {
        let tally = listening("kept_open", |port| {
            let mut stream = connect(port);
            sleep(LONGER);
            for _ in 0..2 {
                // In two parts, so that the wait has begun when the request is handed on.
                let headers = headers(port, "/v1/logs", events());
                let (first, rest) = headers.split_at(10);
                send(&mut stream, first);
                sleep(APART);
                send(&mut stream, rest);
                send(&mut stream, events());
                assert_eq!(status(&mut stream), "200");
                sleep(LONGER);
            }
        });
        assert_eq!(tally.refused, [0; Refusal::ALL.len()]);
    }

    #[test]
    fn a_delivery_follows_metrics_on_the_same_connection() {
        let tally = listening("after_metrics", |port| {
            let mut stream = connect(port);
            let metrics = "{}";
            send(&mut stream, &headers(port, "/v1/metrics", metrics));
            sleep(APART);
            send(&mut stream, metrics);
            assert_eq!(status(&mut stream), "200");
            sleep(LONGER);
            send(&mut stream, &headers(port, "/v1/logs", events()));
            send(&mut stream, events());
            assert_eq!(status(&mut stream), "200");
        });
        assert_eq!(tally.refused, [0; Refusal::ALL.len()]);
    }

    /// Another program is put at a path that is followed.
    #[cfg(unix)]
    mod replaced {
        use std::fs;
        use std::path::Path;
        use std::process::Command;

        use super::*;

        const SHORT: Waits = Waits {
            head: WAIT,
            look: Duration::from_millis(20),
            check: Duration::from_secs(10),
            again: AGAIN,
            grace: Duration::from_secs(10),
        };

        fn put(text: &str, at: &Path) {
            let script = r#"printf '#!/bin/sh\n%s\n' "$1" > "$2.new" && chmod 755 "$2.new" && mv -f "$2.new" "$2""#;
            // Another process writes it: a file this one holds open for writing cannot be run.
            let made = Command::new("/bin/sh")
                .args(["-c", script, "sh", text])
                .arg(at)
                .status()
                .unwrap();
            assert!(made.success());
        }

        /// Receives while the program `text` is at the path in the place of another and `send` sends
        /// to the port, for `longest` at most. How it ended, if it did, and what `send` gave.
        fn receiving<T: Send + 'static>(
            test: &str,
            text: &str,
            waits: Waits,
            longest: Duration,
            asked: bool,
            send: impl FnOnce(u16) -> T + Send + 'static,
        ) -> (Option<Ended>, T, PathBuf) {
            let name = format!("tokenprobe_replaced_{test}_{}", std::process::id());
            let root = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            let program = root.join("program");
            put("exit 1", &program);
            let mut followed = Followed::at(program.clone(), Vec::new()).unwrap();
            put(text, &program);

            let store = system::store(&root.join("ledger.jsonl"));
            let place = store.path().to_path_buf();
            let listener = bound(0).unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let (to, from) = mpsc::channel();
            let records = records::Records::below(Recorded::ClaudeCode, root.join("records"));
            let keeper = thread::spawn(move || keeper::run(store, Ok(records), &from));
            let shared = Arc::new(Shared {
                keeper: to,
                store: place,
                port,
            });
            let sending = thread::spawn(move || send(port));
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let stopping = Stopping(Arc::new(AtomicBool::new(asked)));
            let ended = runtime.block_on(async {
                let serving = serve(&listener, shared, waits, &stopping, Some(&mut followed));
                tokio::time::timeout(longest, serving).await
            });
            let sent = sending.join().unwrap();
            drop(runtime);
            keeper.join().unwrap();
            (ended.ok().map(Result::unwrap), sent, root)
        }

        #[test]
        fn one_that_fails_its_check_is_left_alone_for_a_while() {
            let text = r#"echo checked >> "$0.log"; exit 1"#;
            let longest = Duration::from_secs(2);
            let (ended, (), root) = receiving("failed", text, SHORT, longest, false, |_| ());
            assert!(ended.is_none());
            let log = fs::read_to_string(root.join("program.log")).unwrap();
            assert_eq!(log, "checked\n");
            let _ = fs::remove_dir_all(root);
        }

        #[test]
        fn one_that_failed_its_check_goes_on_when_it_passes_a_later_one() {
            // The first check does not end in time, the second fails, and the third passes.
            let text = r#"echo checked >> "$0.log"
case "$(wc -l < "$0.log" | tr -d ' ')" in 1) exec sleep 600;; 2) exit 1;; esac"#;
            let waits = Waits {
                check: Duration::from_secs(2),
                again: Again {
                    first: Duration::from_millis(50),
                    longest: Duration::from_millis(100),
                },
                ..SHORT
            };
            let longest = Duration::from_secs(60);
            let (ended, (), root) = receiving("later", text, waits, longest, false, |_| ());
            assert!(matches!(ended, Some(Ended::Replaced(_))));
            let _ = fs::remove_dir_all(root);
        }

        #[test]
        fn a_request_that_came_is_answered_before_another_program_goes_on() {
            let send = |port| {
                let mut stream = connect(port);
                super::send(&mut stream, &headers(port, "/v1/logs", events()));
                let (first, rest) = events().split_at(1);
                super::send(&mut stream, first);
                // Another program has passed its check long before.
                sleep(LONGER);
                super::send(&mut stream, rest);
                status(&mut stream)
            };
            let longest = Duration::from_secs(20);
            let (ended, answer, root) =
                receiving("answered", "exit 0", SHORT, longest, false, send);
            assert!(matches!(ended, Some(Ended::Replaced(_))));
            assert_eq!(answer, "200");
            let _ = fs::remove_dir_all(root);
        }

        #[test]
        fn a_request_that_takes_too_long_is_cut_off_for_another_program() {
            let send = |port| {
                let mut stream = connect(port);
                super::send(&mut stream, &headers(port, "/v1/logs", events()));
                let since = Instant::now();
                let _ = stream.read(&mut [0; 1]);
                since.elapsed()
            };
            let waits = Waits {
                grace: Duration::from_secs(1),
                ..SHORT
            };
            let longest = Duration::from_secs(20);
            let (ended, waited, root) = receiving("cut_off", "exit 0", waits, longest, false, send);
            assert!(matches!(ended, Some(Ended::Replaced(_))));
            assert!(waited < BODY_WAIT, "{waited:?}");
            let _ = fs::remove_dir_all(root);
        }

        #[test]
        fn a_stop_that_was_asked_for_before_it_receives_is_a_stop() {
            let longest = Duration::from_secs(20);
            let (ended, (), root) = receiving("asked", "exit 0", SHORT, longest, true, |_| ());
            assert!(matches!(ended, Some(Ended::Stopped)));
            let _ = fs::remove_dir_all(root);
        }
    }
}
