//! The socket that is handed on to the program put in the place of this one, and taken from the one
//! before or from a service manager. Both go by the protocol of systemd (`LISTEN_FDS`).
//!
//! ```text
//! on    the socket stays open over the change ─> its number and this process in the environment
//! back  the change failed ─> the socket is closed again in whatever this process starts
//! taken the environment names none ─> None: a port is bound
//!       one, of TCP, at 127.0.0.1 ─> it is used, and `--port` is not looked at
//!       any other ─> why `listen` does not start
//! ```
//!
//! The number of the socket is not changed: to move it to the one systemd begins with would close
//! what this process has there, and it goes on with that when the change fails. So the number is told
//! by `LISTEN_FDS_FIRST_FD`, which the crate `listenfd` reads beside the names of systemd.

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::os::fd::AsRawFd;
use std::process::{self, Command};

use listenfd::ListenFd;
use rustix::io::{FdFlags, fcntl_setfd};

const COUNT: &str = "LISTEN_FDS";
const PROCESS: &str = "LISTEN_PID";
const FIRST: &str = "LISTEN_FDS_FIRST_FD";
const NAMES: &str = "LISTEN_FDNAMES";

/// Every variable that tells of a socket: a program that is to have none is started without them.
pub(super) const VARIABLES: [&str; 4] = [COUNT, PROCESS, FIRST, NAMES];

/// The socket this process was given, if it was given one. It is called before there is a thread,
/// since it changes the environment.
pub(super) fn taken() -> Result<Option<TcpListener>, String> {
    let mut given = ListenFd::from_env();
    match given.len() {
        0 => return Ok(None),
        1 => {}
        _ => {
            return Err("it was handed more than one socket, and listens at one alone".to_string());
        }
    }
    let unusable = |why: io::Error| format!("the socket it was handed cannot be used: {why}");
    let Some(listener) = given.take_tcp_listener(0).map_err(unusable)? else {
        return Err("the socket it was handed is gone".to_string());
    };
    let address = listener.local_addr().map_err(unusable)?;
    if address.ip() != Ipv4Addr::LOCALHOST {
        return Err(format!(
            "the socket it was handed is at {address}, and events are received at {} alone",
            Ipv4Addr::LOCALHOST
        ));
    }
    Ok(Some(listener))
}

/// Has the program that `command` puts in the place of this one take the socket.
pub(super) fn on(listener: &TcpListener, command: &mut Command) -> io::Result<()> {
    fcntl_setfd(listener, FdFlags::empty())?;
    command
        .env(COUNT, "1")
        .env(PROCESS, process::id().to_string())
        .env(FIRST, listener.as_raw_fd().to_string())
        .env_remove(NAMES);
    Ok(())
}

/// Keeps the socket to this process again.
pub(super) fn back(listener: &TcpListener) -> io::Result<()> {
    Ok(fcntl_setfd(listener, FdFlags::CLOEXEC)?)
}
