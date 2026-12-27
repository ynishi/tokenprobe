//! `listen`: receives the events Claude Code sends while it works, at this machine's loopback
//! address alone, and keeps the calls they tell of. Nothing is sent anywhere.
//!
//! ```text
//! POST /v1/logs ─> guard ─> body, at most MAX_BODY, within BODY_WAIT ─> read ─> the ledger ─> received
//!                    └─ refused        └─ refused                                 └─ not kept: sent again
//! POST /v1/metrics ─> guard ─> received, not read
//! SIGINT | SIGTERM ─> no more requests; what was handed to the ledger is finished
//! ```
//!
//! What always holds:
//!
//! - A page of a browser on this machine gets nothing in: a request with an `Origin`, for another
//!   host than this address and port, or that is not plain JSON is refused.
//! - A delivery is answered as received when what could be read of it is kept. A record that cannot be read
//!   is counted and its reason written, since it would be no better when sent again.
//! - A delivery cut off by the stop was not answered; sent again, what was kept of it adds nothing.
//! - Every refusal is counted by its reason. A reason is written when it first comes and, with its
//!   count, when the command stops.
//! - The stop ends: a write waits for the lock of the ledger for [`LOCK_WAIT`] at most, and a
//!   delivery that waited that long behind others is not kept, to be sent again.
//! - That what it says cannot be written is no reason to stop receiving.
//! - The counts said at the stop are those of the deliveries, added up: a call on which what was
//!   received differs counts once for each delivery that added to it.

use std::error::Error;
use std::future::poll_fn;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;
use std::time::{Duration, Instant};

use crate::reader::claude_code::decode;
use crate::reader::ports::Unused;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use tokenprobe_core::app::{self, Clock, Imported, Open, Stopped};
use tokenprobe_core::domain::received::Path as CallPath;
use tokenprobe_core::domain::words::Moment;
use tokio::net::TcpListener;

use crate::facts::{Found, found};
use crate::ledger::{LOCK_WAIT, LedgerFile};
use crate::system::{StartedAt, tried};

/// The port an exporter of OTLP over HTTP sends to when it is given none.
pub const PORT: u16 = 4318;
/// The longest body taken in, in bytes.
const MAX_BODY: usize = 4 * 1024 * 1024;
/// The longest the body of a request is waited for.
const BODY_WAIT: Duration = Duration::from_secs(10);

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
}

impl Refusal {
    /// Every one, each at the place its number names.
    const ALL: [Refusal; 7] = [
        Refusal::Origin,
        Refusal::Host,
        Refusal::NotJson,
        Refusal::Encoded,
        Refusal::TooLong,
        Refusal::Stalled,
        Refusal::Broken,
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
        }
    }

    fn status(self) -> StatusCode {
        match self {
            Refusal::Origin | Refusal::Host => StatusCode::FORBIDDEN,
            Refusal::NotJson | Refusal::Encoded => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Refusal::TooLong => StatusCode::PAYLOAD_TOO_LARGE,
            Refusal::Stalled => StatusCode::REQUEST_TIMEOUT,
            Refusal::Broken => StatusCode::BAD_REQUEST,
        }
    }
}

/// The address listened on, as the setting of Claude Code writes it.
pub fn endpoint(port: u16) -> String {
    format!("http://{}:{port}", Ipv4Addr::LOCALHOST)
}

/// What was received since the start.
#[derive(Default)]
struct Tally {
    calls: Imported,
    unreadable: u64,
    without_id: u64,
    failed: u64,
    /// The values of the calls kept that could not be used.
    unused: Unused,
    /// The requests refused, by reason.
    refused: [u64; Refusal::ALL.len()],
}

struct Shared {
    ledger: LedgerFile,
    /// The ledger as far as it was read. One delivery at a time goes on from it.
    open: Mutex<Open>,
    port: u16,
    tally: Mutex<Tally>,
}

impl Shared {
    /// Counts a refused request, and says the reason when it first comes.
    fn refuse(&self, why: Refusal) -> StatusCode {
        let mut tally = self.tally.lock().unwrap_or_else(PoisonError::into_inner);
        tally.refused[why as usize] += 1;
        if tally.refused[why as usize] == 1 {
            say(&format!("a request was refused: {}", why.why()));
        }
        why.status()
    }

    /// Keeps the calls of a delivery that came at `since`. Whether the ledger took them.
    fn take(&self, body: &[u8], since: Instant) -> bool {
        let batch = decode(body);
        // A clock that cannot be read is no reason to lose the delivery.
        let at = StartedAt::read().map_or(Moment(0), |at| at.now());
        let found = found(batch.facts(), batch.unreadable(), CallPath::Event, at);
        let kept = self.keep(&found, since);
        for input in &found.unread {
            say(&format!("a record could not be read: {}", input.why));
        }
        if let Err(error) = &kept {
            say(&format!("a delivery was not kept: {error}"));
        }
        let mut tally = self.tally.lock().unwrap_or_else(PoisonError::into_inner);
        tally.unreadable += found.unread.len() as u64;
        tally.without_id += batch.ignored().without_call_key();
        match kept {
            Ok(came) => {
                tally.calls.new += came.new;
                tally.calls.joined += came.joined;
                tally.calls.same += came.same;
                tally.calls.again += came.again;
                tally.calls.differing += came.differing;
                tally.unused.add(batch.unused());
                tally.unused.add(found.unused);
                true
            }
            Err(_) => {
                tally.failed += 1;
                false
            }
        }
    }

    fn keep(&self, found: &Found, since: Instant) -> Result<Imported, Box<dyn Error>> {
        if found.calls.is_empty() && found.unread.is_empty() {
            return Ok(Imported::default());
        }
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        // Else each one in line would wait for the lock in its turn, and the stop with them.
        if since.elapsed() >= LOCK_WAIT {
            return Err("it waited too long behind other deliveries".into());
        }
        let kept: Result<Imported, Stopped> = tried(|| {
            let Found { calls, unread, .. } = found.clone();
            let mut writer = self.ledger.clone();
            // Left as one that has read nothing when this stops, so the next reads all of it.
            let from = std::mem::take(&mut *open);
            let (came, now) =
                app::import(from, calls, Vec::new(), unread, &self.ledger, &mut writer)?;
            *open = now;
            Ok(came)
        });
        Ok(kept?)
    }
}

/// Says something to who watches the command; that no one does is no reason to stop.
fn say(text: &str) {
    let _ = writeln!(io::stderr(), "tokenprobe: {text}");
}

/// Receives until it is stopped.
pub fn run(ledger: &Path, port: u16) -> Result<(), Box<dyn Error>> {
    let ledger = LedgerFile::made(ledger)?;
    // A ledger that cannot be read is said now, and not with the first call.
    app::book(&ledger)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let shared = runtime.block_on(serve(ledger, port))?;
    // This waits for the deliveries that were handed to the ledger.
    drop(runtime);
    let tally = shared.tally.lock().unwrap_or_else(PoisonError::into_inner);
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

async fn serve(ledger: LedgerFile, port: u16) -> Result<Arc<Shared>, Box<dyn Error>> {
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
        ledger,
        open: Mutex::default(),
        port,
        tally: Mutex::default(),
    });
    let router = Router::new()
        .route("/v1/logs", post(logs))
        .route("/v1/metrics", post(metrics))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(Arc::clone(&shared));
    let serving = tokio::spawn(async move { axum::serve(listener, router).await });
    stop.asked().await;
    serving.abort();
    Ok(shared)
}

/// What the sender reads as received.
fn taken() -> Response {
    ([(header::CONTENT_TYPE, "application/json")], "{}").into_response()
}

/// Refuses what no exporter sends and a page of a browser could.
fn guard(headers: &HeaderMap, port: u16) -> Result<(), Refusal> {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let host = text(header::HOST).map(str::to_ascii_lowercase);
    let ours = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if headers.contains_key(header::ORIGIN) {
        return Err(Refusal::Origin);
    }
    if !host.is_some_and(|host| ours.contains(&host)) {
        return Err(Refusal::Host);
    }
    let media = text(header::CONTENT_TYPE).and_then(|value| value.split(';').next());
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

/// A request that passed the guard; it is checked before the body is read.
struct Guarded;

impl axum::extract::FromRequestParts<Arc<Shared>> for Guarded {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        shared: &Arc<Shared>,
    ) -> Result<Guarded, StatusCode> {
        let guarded = guard(&parts.headers, shared.port).map(|()| Guarded);
        guarded.map_err(|why| shared.refuse(why))
    }
}

async fn logs(State(shared): State<Arc<Shared>>, _: Guarded, request: Request) -> Response {
    let body = tokio::time::timeout(BODY_WAIT, Bytes::from_request(request, &shared)).await;
    let body = match body {
        Ok(Ok(body)) => body,
        Ok(Err(rejected)) if rejected.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return shared.refuse(Refusal::TooLong).into_response();
        }
        Ok(Err(_)) => return shared.refuse(Refusal::Broken).into_response(),
        Err(_) => return shared.refuse(Refusal::Stalled).into_response(),
    };
    let since = Instant::now();
    match tokio::task::spawn_blocking(move || shared.take(&body, since)).await {
        Ok(true) => taken(),
        Ok(false) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Metrics hold nothing that is used; they are answered so that they are not sent again.
async fn metrics(_: Guarded) -> Response {
    taken()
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
