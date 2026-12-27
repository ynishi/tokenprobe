//! `listen`: receives the events Claude Code sends while it works, at this machine's loopback
//! address alone, and keeps the calls they tell of. Nothing is sent anywhere.
//!
//! ```text
//! POST /v1/logs ─> guard ─> body, at most MAX_BODY ─> read ─> the ledger ─> received
//!                    └─ refused        └─ refused                   └─ not kept: sent again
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

use std::error::Error;
use std::future::poll_fn;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;

use crate::reader::claude_code::decode;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use tokenprobe_core::app::{self, Clock, Imported, Open, Stopped};
use tokenprobe_core::domain::received::Path as CallPath;
use tokenprobe_core::domain::words::Moment;
use tokio::net::TcpListener;

use crate::facts::{Found, found};
use crate::ledger::LedgerFile;
use crate::system::{StartedAt, tried};

/// The port an exporter of OTLP over HTTP sends to when it is given none.
pub const PORT: u16 = 4318;
/// The longest body taken in, in bytes.
const MAX_BODY: usize = 4 * 1024 * 1024;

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
}

struct Shared {
    ledger: LedgerFile,
    /// The ledger as far as it was read. One delivery at a time goes on from it.
    open: Mutex<Open>,
    port: u16,
    tally: Mutex<Tally>,
}

impl Shared {
    /// Keeps the calls of a delivery. Whether the ledger took them.
    fn take(&self, body: &[u8]) -> bool {
        let batch = decode(body);
        // A clock that cannot be read is no reason to lose the delivery.
        let at = StartedAt::read().map_or(Moment(0), |at| at.now());
        let found = found(batch.facts(), batch.unreadable(), CallPath::Event, at);
        let kept = self.keep(&found);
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
                tally.calls.differing += came.differing;
                true
            }
            Err(_) => {
                tally.failed += 1;
                false
            }
        }
    }

    fn keep(&self, found: &Found) -> Result<Imported, Stopped> {
        if found.calls.is_empty() && found.unread.is_empty() {
            return Ok(Imported::default());
        }
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        tried(|| {
            let Found { calls, unread } = found.clone();
            let mut writer = self.ledger.clone();
            // Left as one that has read nothing when this stops, so the next reads all of it.
            let from = std::mem::take(&mut *open);
            let (came, now) =
                app::import(from, calls, Vec::new(), unread, &self.ledger, &mut writer)?;
            *open = now;
            Ok(came)
        })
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
    let calls = &tally.calls;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "calls: {} new, {} held from the records, {} held already, {} that differ from what is held",
        calls.new, calls.joined, calls.same, calls.differing
    )?;
    writeln!(out, "calls without an id, not kept: {}", tally.without_id)?;
    writeln!(out, "records that could not be read: {}", tally.unreadable)?;
    writeln!(out, "deliveries that were not kept: {}", tally.failed)?;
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
    writeln!(out, "listening on {}", endpoint(port))?;
    out.flush()?;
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
fn guard(headers: &HeaderMap, port: u16) -> Result<(), StatusCode> {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let host = text(header::HOST).map(str::to_ascii_lowercase);
    let ours = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if headers.contains_key(header::ORIGIN) || !host.is_some_and(|host| ours.contains(&host)) {
        return Err(StatusCode::FORBIDDEN);
    }
    let media = text(header::CONTENT_TYPE).and_then(|value| value.split(';').next());
    let is_json = media.is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"));
    let mut encodings = headers.get_all(header::CONTENT_ENCODING).iter();
    let is_plain = encodings.all(|coding| coding.as_bytes().eq_ignore_ascii_case(b"identity"));
    if is_json && is_plain {
        Ok(())
    } else {
        Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)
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
        guard(&parts.headers, shared.port).map(|()| Guarded)
    }
}

async fn logs(State(shared): State<Arc<Shared>>, _: Guarded, body: Bytes) -> Response {
    match tokio::task::spawn_blocking(move || shared.take(&body)).await {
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
