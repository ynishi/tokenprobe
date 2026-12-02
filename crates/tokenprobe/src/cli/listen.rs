//! `listen`: waits at this machine's loopback address for the events Claude Code
//! exports, and hands each delivery to the ledger (REQ-35, ADR-4, ADR-42).
//!
//! ```text
//! tokenprobe listen [--port <PORT>]
//!
//! Args ──> run ──> runtime (current thread) ──> TcpListener 127.0.0.1:<port>
//!                                                  │  announce: one line, flushed
//!   POST /v1/logs ────┐
//!   POST /v1/metrics ─┴─> guard (origin, host, content type, encoding) ──> 403 | 415
//!                    /v1/logs: body limit ──> 413 | 400
//!                              Ledger::receive_events (spawn_blocking)
//!                                  │ the closure adds to the Tally itself
//!                                  └─ 200 {}  |  503 when the ledger fails
//!                    /v1/metrics: 200 {}   (the body is not read)
//!                    anything else ─────> 404 | 405 (axum's own)
//!   SIGINT | SIGTERM ──> stop taking requests, wait for open ones
//!                        └─ a second signal, or GRACE: cut them short
//!                     ──> the blocking tasks end ──> StoppedOutput
//! ```
//!
//! Invariants:
//!
//! - The listener is bound to `127.0.0.1` and to no other address, and the port
//!   is the only thing the user chooses. Nothing is sent anywhere.
//! - Both paths take the same [`guard`]: a request that carries an `Origin`
//!   (a page of a browser sent it) or whose `Host` is not `127.0.0.1:<port>` or
//!   `localhost:<port>` (DNS rebinding) is refused with 403, one whose
//!   `Content-Type` is not `application/json` (parameters allowed) or that has a
//!   `Content-Encoding` other than `identity` with 415. The exporter of the
//!   provider sets none of those, so it passes; a page of a browser on the same
//!   machine cannot make a request that passes.
//! - A handler passes the bytes of a body to the core and maps the result to a
//!   status; it decides nothing about the events. An event the core cannot read
//!   is counted by the core as unreadable, and the delivery is still answered
//!   200: once it is accepted it is not sent again, and refusing it would only
//!   make the sender send the same unreadable bytes again.
//! - A ledger that cannot take a delivery is answered 503, which the provider's
//!   exporter retries; what was stored before the failure stays, and the same
//!   delivery received again counts what is there as the same. The body of an
//!   error response says nothing of what was sent or why.
//! - The ledger is opened once, before the listener is bound, and shared by the
//!   handlers. The core's `Ledger` is `Send` and `Sync` (its own doc says that
//!   a shared reference can be used from several threads), so it is held in an
//!   `Arc` without a lock; the file work runs on the runtime's blocking pool,
//!   never on the thread that serves requests.
//! - What a delivery adds to the [`Tally`] is added in the blocking task itself,
//!   so a client that goes away does not make the delivery uncounted. The tally
//!   is read after the runtime has ended, which waits for the blocking tasks.
//! - The sums over deliveries are the core's (`ReceiveReport::absorb`). The
//!   counts of what only this module sees (bodies taken in, bodies the ledger
//!   could not take, requests refused, the last error) are the tally's own.
//! - The address is announced after the listener is bound and the signal
//!   handlers are installed, so a signal sent once the line is read is always
//!   a stop.
//! - The first stop signal ends the taking of new requests and waits for the
//!   open ones; a second signal, or [`GRACE`] after the first, ends that wait
//!   and cuts the open connections, which the output of the stop says.
//!
//! # Errors
//!
//! `Runtime`: the runtime could not be built. `Signals`: the signal handlers
//! could not be installed. `Bind`: the port cannot be listened on, because it is
//! in use or not allowed; choose another with `--port`, or `--port 0`. `Serve`:
//! the server stopped with an I/O error. `Write`: the announcing line could not
//! be written. The exit code is the same for each ([`super::error`]). A ledger
//! error during the run is not an exit: it is a 503 and a count, and the last
//! one is in the output of the stop, as `Receive`.

use std::future::{Future, poll_fn};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use tokenprobe::app::receive::ReceiveReport;
use tokenprobe::infra::ledger::Ledger;
use tokio::net::TcpListener;

use super::error::CliError;
use super::location::Location;
use super::output::{ListeningOutput, StoppedOutput};
use super::render;

/// The port the provider's exporter uses when it is given none (OTLP over
/// HTTP).
pub(super) const DEFAULT_PORT: u16 = 4318;

/// The longest body, in bytes, a request may carry. A longer one is refused with
/// 413.
pub(super) const MAX_BODY: usize = 4 * 1024 * 1024;

/// How long the open requests are waited for after the first stop signal,
/// before they are cut.
pub(super) const GRACE: Duration = Duration::from_secs(10);

/// What `last_error` says of a delivery whose task panicked.
const LOST: &str = "a delivery of events was lost: the task that took it in panicked";

/// The address listened on, as the provider's endpoint setting writes it. The
/// one definition, used by `listen` and by `setup`.
pub(super) fn endpoint(port: u16) -> String {
    format!("http://{}:{port}", Ipv4Addr::LOCALHOST)
}

/// What this run received. The sums over deliveries are the core's report; the
/// rest is what only this module sees.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Tally {
    /// The reports of the deliveries the ledger took in, added up.
    pub(super) received: ReceiveReport,
    /// Deliveries the ledger took in.
    pub(super) bodies: u64,
    /// Deliveries the ledger could not take.
    pub(super) failed: u64,
    /// Requests refused: by the guard, by the limit on the body, or because the
    /// body could not be read.
    pub(super) refused: u64,
    /// The last error of the ledger, as one line.
    pub(super) last_error: Option<String>,
    /// Whether the wait for open connections was ended by a second signal or by
    /// the deadline.
    pub(super) cut_short: bool,
}

/// What the handlers share.
struct Shared {
    ledger: Ledger,
    port: u16,
    tally: Mutex<Tally>,
}

impl Shared {
    fn tally(&self) -> MutexGuard<'_, Tally> {
        // A total that a panicking handler left half added is still a count of
        // what was received.
        self.tally.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts a refused request and answers it with `status`.
    fn refuse(&self, status: StatusCode) -> Response {
        let mut tally = self.tally();
        tally.refused = tally.refused.saturating_add(1);
        status.into_response()
    }

    /// Counts a delivery whose task did not end with a result (it panicked),
    /// as one the ledger could not take. Only the fact is kept.
    fn lost(&self) {
        let mut tally = self.tally();
        tally.failed = tally.failed.saturating_add(1);
        tally.last_error = Some(LOST.to_owned());
    }

    /// Hands `body` to the ledger and counts the result. It runs on a blocking
    /// thread and counts there, so that it is counted whether or not anyone
    /// still waits for the answer. Whether the ledger took the delivery in.
    fn take_in(&self, body: &[u8]) -> bool {
        let result = self.ledger.receive_events(body);
        let mut tally = self.tally();
        match result {
            Ok(report) => {
                tally.bodies = tally.bodies.saturating_add(1);
                tally.received.absorb(&report);
                true
            }
            Err(error) => {
                tally.failed = tally.failed.saturating_add(1);
                tally.last_error = Some(CliError::Receive(error).line());
                false
            }
        }
    }
}

/// Listens until a stop signal, and returns the output of the stop. `announce`
/// is given the first line, ending in a line break, as soon as the address is
/// listened on.
pub(super) fn run(
    json: bool,
    port: u16,
    location: Location,
    ledger: Ledger,
    announce: &mut dyn FnMut(&str) -> Result<(), CliError>,
) -> Result<String, CliError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(CliError::Runtime)?;
    let (shared, cut_short) = runtime.block_on(serve(port, ledger, json, announce))?;
    // Dropping the runtime waits for the blocking tasks that are running, so
    // that every delivery that was handed to the ledger is counted below.
    drop(runtime);
    let mut tally = shared.tally().clone();
    tally.cut_short = cut_short;
    render(
        json,
        &StoppedOutput::new(location, &tally),
        StoppedOutput::text,
    )
}

/// Serves until the stop, and returns what the handlers share and whether the
/// wait for open connections was cut short.
async fn serve(
    port: u16,
    ledger: Ledger,
    json: bool,
    announce: &mut dyn FnMut(&str) -> Result<(), CliError>,
) -> Result<(Arc<Shared>, bool), CliError> {
    let mut graceful = Stop::register().map_err(CliError::Signals)?;
    let mut forced = Stop::register().map_err(CliError::Signals)?;
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .await
        .map_err(|source| CliError::Bind { port, source })?;
    let bound = listener
        .local_addr()
        .map_err(|source| CliError::Bind { port, source })?;
    let line = render(
        json,
        &ListeningOutput::new(endpoint(bound.port())),
        ListeningOutput::text,
    )?;
    announce(&line)?;

    let shared = Arc::new(Shared {
        ledger,
        port: bound.port(),
        tally: Mutex::new(Tally::default()),
    });
    let serving = async {
        axum::serve(listener, router(Arc::clone(&shared)))
            .with_graceful_shutdown(async move { graceful.wait().await })
            .await
    };
    // After the first signal: a second one, or the deadline, ends the wait.
    let giving_up = async {
        forced.wait().await;
        race(forced.wait(), tokio::time::sleep(GRACE)).await;
    };
    let cut_short = match race(serving, giving_up).await {
        Ended::First(result) => {
            result.map_err(CliError::Serve)?;
            false
        }
        Ended::Second(()) => true,
    };
    Ok((shared, cut_short))
}

/// Which of two futures completed first, with its output.
enum Ended<A, B> {
    First(A),
    Second(B),
}

/// Runs both futures until one completes. The first is polled first.
async fn race<A: Future, B: Future>(first: A, second: B) -> Ended<A::Output, B::Output> {
    let mut first = pin!(first);
    let mut second = pin!(second);
    poll_fn(|context| {
        if let Poll::Ready(output) = first.as_mut().poll(context) {
            return Poll::Ready(Ended::First(output));
        }
        if let Poll::Ready(output) = second.as_mut().poll(context) {
            return Poll::Ready(Ended::Second(output));
        }
        Poll::Pending
    })
    .await
}

fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/v1/logs", post(logs))
        .route("/v1/metrics", post(metrics))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(shared)
}

/// 200 and an empty JSON object, which is what the provider's exporter reads
/// as received.
fn received() -> Response {
    ([(header::CONTENT_TYPE, "application/json")], "{}").into_response()
}

/// The one rule that decides whether a request of either path is taken at all.
/// `port` is the port that is listened on.
fn guard(headers: &HeaderMap, port: u16) -> Result<(), StatusCode> {
    if headers.contains_key(header::ORIGIN) {
        return Err(StatusCode::FORBIDDEN);
    }
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .map(str::to_ascii_lowercase);
    let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !host.is_some_and(|host| allowed.contains(&host)) {
        return Err(StatusCode::FORBIDDEN);
    }
    let json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"));
    if !json {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let plain = headers
        .get_all(header::CONTENT_ENCODING)
        .iter()
        .all(|value| {
            value
                .to_str()
                .is_ok_and(|coding| coding.trim().eq_ignore_ascii_case("identity"))
        });
    if !plain {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    Ok(())
}

/// The length the request says its body has, when it says.
fn declared_length(request: &Request) -> Option<u64> {
    request
        .headers()
        .get(header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

/// The provider's logs: the body goes to the ledger as it is.
async fn logs(State(shared): State<Arc<Shared>>, request: Request) -> Response {
    if let Err(status) = guard(request.headers(), shared.port) {
        return shared.refuse(status);
    }
    if declared_length(&request).is_some_and(|length| length > MAX_BODY as u64) {
        return shared.refuse(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let body = match Bytes::from_request(request, &()).await {
        Ok(body) => body,
        Err(rejection) => return shared.refuse(rejection.status()),
    };
    let worker = Arc::clone(&shared);
    match tokio::task::spawn_blocking(move || worker.take_in(&body)).await {
        Ok(true) => received(),
        // The ledger could not take it in, which the sender may try again.
        Ok(false) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        // The task panicked or was cancelled; its payload is not kept, since it
        // may hold what was received.
        Err(_) => {
            shared.lost();
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The provider's metrics: not used, and answered so that they are not sent
/// again.
async fn metrics(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    match guard(&headers, shared.port) {
        Ok(()) => received(),
        Err(status) => shared.refuse(status),
    }
}

/// The signals that stop the command, installed before the address is
/// announced.
#[cfg(unix)]
struct Stop {
    terminate: tokio::signal::unix::Signal,
    interrupt: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Stop {
    fn register() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
        })
    }

    /// Completes at the next SIGTERM or SIGINT this value has not seen.
    async fn wait(&mut self) {
        poll_fn(|context| {
            // Both are polled, so that both keep the task's waker.
            let terminated = self.terminate.poll_recv(context).is_ready();
            let interrupted = self.interrupt.poll_recv(context).is_ready();
            if terminated || interrupted {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

/// Ctrl-C is the one stop signal where there is no SIGTERM.
#[cfg(windows)]
struct Stop {
    ctrl_c: tokio::signal::windows::CtrlC,
}

#[cfg(windows)]
impl Stop {
    /// Installs the handler; a handler that cannot be installed is an error
    /// here, not a stop.
    fn register() -> io::Result<Self> {
        Ok(Self {
            ctrl_c: tokio::signal::windows::ctrl_c()?,
        })
    }

    /// Completes at the next Ctrl-C this value has not seen (or when the
    /// signal source is gone, which also ends the wait).
    async fn wait(&mut self) {
        self.ctrl_c.recv().await;
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn the_endpoint_is_the_loopback_address_and_the_port() {
        assert_eq!(endpoint(4318), "http://127.0.0.1:4318");
        assert_eq!(endpoint(9), "http://127.0.0.1:9");
    }

    #[test]
    fn a_delivery_whose_task_panicked_is_counted_failed_with_the_fact_only() {
        let dir =
            std::env::temp_dir().join(format!("tokenprobe-listen-unit-{}", std::process::id()));
        let shared = Shared {
            ledger: tokenprobe::infra::ledger::open(&dir).expect("opened"),
            port: 9,
            tally: Mutex::new(Tally::default()),
        };
        shared.lost();
        shared.lost();
        let tally = shared.tally().clone();
        assert_eq!(tally.failed, 2);
        assert_eq!(tally.bodies, 0);
        assert_eq!(tally.last_error.as_deref(), Some(LOST));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_default_port_is_the_one_of_otlp_over_http() {
        assert_eq!(DEFAULT_PORT, 4318);
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(*name, HeaderValue::from_static(value));
        }
        headers
    }

    const GOOD: [(&str, &str); 2] = [
        ("host", "127.0.0.1:9"),
        ("content-type", "application/json"),
    ];

    #[test]
    fn the_exporter_of_the_provider_passes() {
        assert_eq!(guard(&headers(&GOOD), 9), Ok(()));
        let with_parameter = headers(&[
            ("host", "localhost:9"),
            ("content-type", "Application/JSON; charset=utf-8"),
            ("content-encoding", "identity"),
        ]);
        assert_eq!(guard(&with_parameter, 9), Ok(()));
    }

    #[test]
    fn an_origin_is_forbidden_whatever_else_is_right() {
        let mut request = headers(&GOOD);
        request.append("origin", HeaderValue::from_static("http://example.test"));
        assert_eq!(guard(&request, 9), Err(StatusCode::FORBIDDEN));
    }

    #[test]
    fn a_host_other_than_this_address_and_port_is_forbidden() {
        for host in ["example.test:9", "127.0.0.1:10", "127.0.0.1", "localhost"] {
            let request = headers(&[("host", host), ("content-type", "application/json")]);
            assert_eq!(guard(&request, 9), Err(StatusCode::FORBIDDEN), "{host}");
        }
        let without_host = headers(&[("content-type", "application/json")]);
        assert_eq!(guard(&without_host, 9), Err(StatusCode::FORBIDDEN));
    }

    #[test]
    fn another_content_type_or_an_encoding_is_415() {
        for content_type in ["text/plain", "application/x-protobuf", "application/jsonx"] {
            let request = headers(&[("host", "127.0.0.1:9"), ("content-type", content_type)]);
            assert_eq!(
                guard(&request, 9),
                Err(StatusCode::UNSUPPORTED_MEDIA_TYPE),
                "{content_type}"
            );
        }
        let without = headers(&[("host", "127.0.0.1:9")]);
        assert_eq!(guard(&without, 9), Err(StatusCode::UNSUPPORTED_MEDIA_TYPE));
        let mut encoded = headers(&GOOD);
        encoded.append("content-encoding", HeaderValue::from_static("gzip"));
        assert_eq!(guard(&encoded, 9), Err(StatusCode::UNSUPPORTED_MEDIA_TYPE));
    }
}
