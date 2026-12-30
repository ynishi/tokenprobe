//! `listen`: receives the events Claude Code sends while it works, at this machine's loopback
//! address alone, and keeps the calls they tell of and which call asked for which tool call. So a
//! label an agent gives through `mcp` while the session runs is on the rows with no import
//! (ADR-170).
//!
//! ```text
//! a connection ─> headers of a request, within HEAD_WAIT of their first bytes ─> what is asked for
//!                    └─ closed, and counted
//! POST /v1/logs ─> guard ─> body, at most MAX_BODY, within BODY_WAIT ─> keeper ─> kept ─> received
//!                    └─ refused        └─ refused                          └─ not kept: sent again
//! POST /v1/metrics ─> guard ─> body, as of the logs ─> received, not read
//! GET /v1/who ─> where it comes from alone is guarded ─> which program, and for which store
//! SIGINT | SIGTERM ─> no more requests; what was handed to the keeper is finished
//! ```
//!
//! | module | holds |
//! |---|---|
//! | `head` | the wait for the headers of a request |
//! | `keeper` | the one thread that has the store and the counts |
//! | `who` | who listens at a port, as it is answered and asked |
//!
//! What always holds:
//!
//! - A page of a browser on this machine gets nothing in: a request with an `Origin`, for another
//!   host than this address and port, or that is to be kept and is not plain JSON is refused.
//! - A connection that sends nothing stays open. One that sends a part of the headers of a request
//!   and no more is closed after [`HEAD_WAIT`]. What is measured are the headers that begin to
//!   arrive while a request is waited for, not what came in behind the request before it.
//! - A delivery is answered as received when what could be read of it is kept. A record that cannot be read
//!   is counted and its reason written, since it would be no better when sent again.
//! - A delivery cut off by the stop was not answered; sent again, what was kept of it adds nothing.
//! - Every refusal is counted by its reason. A reason is written when it first comes and, with its
//!   count, when the command stops.
//! - The stop ends: a write waits for the lock of a file for [`LOCK_WAIT`] at most, and a delivery
//!   that waited that long behind others is not kept, to be sent again.
//! - That what it says cannot be written is no reason to stop receiving.
//! - The counts said at the stop are those of the deliveries, added up: a call on which what was
//!   received differs counts once for each delivery that added to it, and one that an older ledger
//!   holds counts as new while that ledger is still being taken in.
//!
//! [`LOCK_WAIT`]: crate::system::LOCK_WAIT

mod head;
mod keeper;
pub mod who;

use std::collections::BTreeSet;
use std::error::Error;
use std::future::poll_fn;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::task::Poll;
use std::thread;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tokenprobe_core::app::stopped::Stopped;
use tokenprobe_core::ports::{CallRepository, SubagentRepository};
use tokenprobe_store::Store;
use tokio::net::TcpListener;

use self::head::{Head, Heads};
use self::keeper::{Message, Tally};
use self::who::Who;
use crate::system;

/// The port an exporter of OTLP over HTTP sends to when it is given none.
pub const PORT: u16 = 4318;
/// The longest body taken in, in bytes.
const MAX_BODY: usize = 4 * 1024 * 1024;
/// The longest the body of a request is waited for.
const BODY_WAIT: Duration = Duration::from_secs(10);
/// The longest the headers of a request are waited for, once they began to arrive.
const HEAD_WAIT: Duration = Duration::from_secs(10);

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
    /// To the thread that has the store.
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
}

/// Says something to who watches the command; that no one does is no reason to stop.
fn say(text: &str) {
    let _ = writeln!(io::stderr(), "tokenprobe: {text}");
}

/// Receives until it is stopped.
pub fn run(ledger: &Path, port: u16) -> Result<(), Box<dyn Error>> {
    let store = system::store(ledger);
    // A store that cannot be read is said now, and not with the first call.
    opened(&store)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let place = store.path().to_path_buf();
    let (to, from) = mpsc::channel();
    let keeper = thread::spawn(move || keeper::run(store, &from));
    let served = runtime.block_on(serve(place, to, port));
    // This waits for the deliveries that were handed over, and leaves no one to hand over more.
    drop(runtime);
    let tally = keeper.join();
    served?;
    let tally = tally.map_err(|_| "what keeps the events ended before its time")?;
    for why in Refusal::ALL {
        let count = tally.refused[why as usize];
        if count > 0 {
            say(&format!("requests refused for {}: {count}", why.why()));
        }
    }
    // What was received is kept whether or not this is read.
    let _ = summary(&tally, &mut io::stdout().lock());
    Ok(())
}

/// Opens the files the events are kept in, where they are there.
fn opened(store: &Store) -> Result<(), Stopped> {
    store.calls().held(&BTreeSet::new())?;
    store.subagents().of_sessions(&BTreeSet::new())?;
    Ok(())
}

/// What was received, as it is written at the stop.
fn summary(tally: &Tally, out: &mut impl Write) -> io::Result<()> {
    let calls = &tally.calls;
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
    writeln!(out, "calls without an id, not kept: {}", tally.without_id)?;
    writeln!(
        out,
        "tool calls tied to the calls that asked for them: {} new",
        tally.tied
    )?;
    writeln!(
        out,
        "results of tool calls that tied nothing: {}",
        tally.untied
    )?;
    writeln!(out, "records that could not be read: {}", tally.unreadable)?;
    writeln!(out, "deliveries that were not kept: {}", tally.failed)?;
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
    Ok(())
}

async fn serve(store: PathBuf, keeper: Sender<Message>, port: u16) -> Result<(), Box<dyn Error>> {
    let mut stop = Stop::installed()?;
    let bound = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await;
    let listener = bound.map_err(|error| {
        format!("port {port} cannot be listened on: {error}; choose another with --port")
    })?;
    let port = listener.local_addr()?.port();
    let mut out = io::stdout();
    let listening = format!("listening on {}", endpoint(port));
    if writeln!(out, "{listening}")
        .and_then(|()| out.flush())
        .is_err()
    {
        say(&listening);
    }
    let shared = Arc::new(Shared {
        keeper,
        store,
        port,
    });
    let serving = tokio::spawn(receive(listener, shared, HEAD_WAIT));
    stop.asked().await;
    serving.abort();
    Ok(())
}

/// Answers what comes to `listener`, waiting `head_wait` for the headers of a request.
async fn receive(
    listener: TcpListener,
    shared: Arc<Shared>,
    head_wait: Duration,
) -> io::Result<()> {
    let router = Router::new()
        .route("/v1/logs", post(logs))
        .route("/v1/metrics", post(metrics))
        .route(who::PATH, get(who))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(head::served))
        .with_state(Arc::clone(&shared));
    let heads = Heads {
        listener,
        shared,
        wait: head_wait,
    };
    axum::serve(heads, router.into_make_service_with_connect_info::<Head>()).await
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

    /// How long headers are waited for here.
    const WAIT: Duration = Duration::from_millis(500);
    /// A time well over it.
    const LONGER: Duration = Duration::from_millis(1500);
    /// Time enough for what was sent to be read by itself.
    const APART: Duration = Duration::from_millis(20);

    /// Receives while `send` sends to the port, and gives what was counted.
    fn listening(test: &str, send: impl FnOnce(u16) + Send + 'static) -> Tally {
        let name = format!("tokenprobe_listen_{test}_{}.jsonl", std::process::id());
        let store = system::store(&std::env::temp_dir().join(name));
        let place = store.path().to_path_buf();
        let _ = std::fs::remove_dir_all(&place);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (to, from) = mpsc::channel();
        let keeper = thread::spawn(move || keeper::run(store, &from));
        let of_shared = place.clone();
        runtime.block_on(async {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let shared = Arc::new(Shared {
                keeper: to,
                store: of_shared,
                port,
            });
            let serving = tokio::spawn(receive(listener, shared, WAIT));
            tokio::task::spawn_blocking(move || send(port))
                .await
                .unwrap();
            serving.abort();
        });
        drop(runtime);
        let tally = keeper.join().unwrap();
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
        include_str!(
            "../../../tokenprobe-claude/tests/fixtures/claude_code_events/two_prompts_events.json"
        )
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
        assert_eq!(tally.calls.new, 5);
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
}
