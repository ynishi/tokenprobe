//! The wait for the headers of a request. What the server reads of a connection passes through
//! [`Watched`], which tells headers that stopped half way from a connection with nothing to send.
//!
//! ```text
//! waiting ─ first bytes ─> waiting until then ─ headers whole ─> serving ─ answered ─> waiting
//!                                  └─ time over: the connection is closed, and counted
//! ```

use std::io::{self, IoSlice};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::extract::Request;
use axum::extract::connect_info::{ConnectInfo, Connected};
use axum::middleware::Next;
use axum::response::Response;
use axum::serve::{IncomingStream, Listener};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Instant, Sleep, sleep_until};

use super::{Refusal, Shared};

/// Where a connection stands.
#[derive(Clone, Copy)]
enum State {
    /// A next request is waited for; once its first bytes came, its headers until this moment.
    Waiting(Option<Instant>),
    /// A request was handed to what answers it.
    Serving,
}

/// Where one connection stands, as its stream and its requests both see it.
#[derive(Clone)]
pub(super) struct Head(Arc<Mutex<State>>);

impl Head {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Until when the headers that began to arrive are waited for, if any did.
    fn until(&self) -> Option<Instant> {
        match *self.state() {
            State::Waiting(until) => until,
            State::Serving => None,
        }
    }

    /// Bytes came: those that begin the headers of a request start its wait.
    fn came(&self, wait: Duration) {
        let mut state = self.state();
        if let State::Waiting(None) = *state {
            *state = State::Waiting(Some(Instant::now() + wait));
        }
    }
}

/// Keeps the [`Head`] of the connection of a request as the request is handed on and answered.
pub(super) async fn served(
    ConnectInfo(head): ConnectInfo<Head>,
    request: Request,
    next: Next,
) -> Response {
    *head.state() = State::Serving;
    let response = next.run(request).await;
    *head.state() = State::Waiting(None);
    response
}

/// The connections of a listener, each watched while it sends headers.
pub(super) struct Heads {
    pub(super) listener: TcpListener,
    pub(super) shared: Arc<Shared>,
    /// The longest the headers of a request are waited for, from their first bytes.
    pub(super) wait: Duration,
}

impl Listener for Heads {
    type Io = Watched;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Watched, SocketAddr) {
        let (stream, address) = Listener::accept(&mut self.listener).await;
        let watched = Watched {
            stream,
            head: Head(Arc::new(Mutex::new(State::Waiting(None)))),
            alarm: None,
            shared: Arc::clone(&self.shared),
            wait: self.wait,
        };
        (watched, address)
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}

impl Connected<IncomingStream<'_, Heads>> for Head {
    fn connect_info(stream: IncomingStream<'_, Heads>) -> Head {
        stream.io().head.clone()
    }
}

/// A connection whose reading fails when the headers of a request take too long.
pub(super) struct Watched {
    stream: TcpStream,
    head: Head,
    /// Wakes the reading when the wait is over.
    alarm: Option<Pin<Box<Sleep>>>,
    shared: Arc<Shared>,
    wait: Duration,
}

impl Watched {
    /// Whether the wait for headers is over; while it is not, `context` is woken when it is.
    fn overdue(&mut self, context: &mut Context<'_>) -> bool {
        let Some(until) = self.head.until() else {
            self.alarm = None;
            return false;
        };
        let alarm = self
            .alarm
            .get_or_insert_with(|| Box::pin(sleep_until(until)));
        if alarm.deadline() != until {
            alarm.as_mut().reset(until);
        }
        alarm.as_mut().poll(context).is_ready()
    }
}

impl AsyncRead for Watched {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        // The server reads on until it has the headers or nothing is there, so this is asked
        // again after the bytes that started the wait.
        if this.overdue(context) {
            // The server closes a connection it cannot read, and reads it no more.
            this.shared.refuse(Refusal::StalledHead);
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        }
        let before = buffer.filled().len();
        ready!(Pin::new(&mut this.stream).poll_read(context, buffer))?;
        if buffer.filled().len() > before {
            this.head.came(this.wait);
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Watched {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write(context, buffer)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffers: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write_vectored(context, buffers)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_flush(context)
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_shutdown(context)
    }
}
