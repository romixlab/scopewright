//! The socket of a running app: agents connect to it, each to a session of its own.

use crate::greeting::{self, Greeting};
use crate::marks;
use crate::outside::{OUTSIDE_SESSIONS_MAX, Outside, OutsideDoor};
use crate::window::Window;
use core::time::Duration;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use sw_agent::Agents;
use sw_mcp::McpFace;
use tokio::io::AsyncReadExt as _;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Semaphore;
use ww_local_socket::{Listener, Peer, PeerPolicy, Stream};
use ww_si::Millis;

/// Most MCP sessions of this PC open at once, beside those of other PCs, which take none of their places; a connection over it is closed unanswered.
pub const SESSIONS_MAX: usize = 32;

/// The pause after a failed accept, so a lasting failure (no file handles left) does not spin.
const ACCEPT_PAUSE: Millis<u32> = Millis::new(200);

/// How long [`McpHost::close`] waits for the socket's own thread to actually unbind it, so a session that won't
/// end can't hang the caller forever.
const CLOSE_WAIT_MAX: Millis<u32> = Millis::new(1_000);

/// Serves an MCP face on a socket of this PC that only its own user can open, on a thread of its own.
///
/// Dropping it closes the socket and ends every session: their actors leave, and the approvals they wait for are
/// withdrawn. [`Self::close`] does the same but waits for the socket to actually unbind, which a plain drop does
/// not: call it where the caller needs `running` to stop seeing this window at once.
#[derive(Debug)]
pub struct McpHost {
    /// Taken by [`Self::close`] or, failing that, the drop.
    runtime: Option<Runtime>,
    window: Window,
    socket: PathBuf,
    /// Loses the way in from other PCs with the host.
    agents: Agents,
}

impl McpHost {
    /// Serves `face` on the first free window's socket in `dir`, which is made when missing, for this user only. While a
    /// tile's agent runs on another PC, that one connects to `outside`.
    ///
    /// # Errors
    ///
    /// When `dir` belongs to someone else, every window's number is taken, or the socket cannot be made.
    pub fn start(face: McpFace, dir: &Path, outside: Outside) -> Result<Self, HostError> {
        ww_local_socket::dir_with(dir, &PeerPolicy::SameUser).map_err(HostError::Folder)?;
        let (window, lock) = claim(dir)?;
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("sw-mcp")
            .enable_all()
            .build()
            .map_err(HostError::Thread)?;
        let socket = window.socket(dir);
        // A socket file that is still there is one of a window that crashed: the lock says no other holds it.
        let listener = {
            let _in = runtime.enter();
            ww_local_socket::listen(&socket, true).map_err(HostError::Listen)?
        };
        let sessions = Arc::new(Semaphore::new(SESSIONS_MAX));
        let door = OutsideDoor {
            face: face.clone(),
            outside,
            runtime: runtime.handle().clone(),
            sessions: Arc::new(Semaphore::new(OUTSIDE_SESSIONS_MAX)),
            open: Mutex::new(Weak::new()),
        };
        let agents = face.agents().clone();
        agents.set_door(Some(Arc::new(door)));
        runtime.spawn(accept((face, sessions), lock, listener));
        marks::listening(window);
        Ok(Self { runtime: Some(runtime), window, socket, agents })
    }

    /// The window's number, which `scopewright mcp --window` takes.
    pub fn window(&self) -> Window {
        self.window
    }

    /// The socket agents connect to.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Closes the socket and ends every session, waiting up to `CLOSE_WAIT_MAX` for the socket's thread to
    /// unbind it: unlike a plain drop, `running` no longer sees this window once this returns.
    ///
    /// # Panics
    ///
    /// Called from inside a tokio runtime, where waiting like this is not allowed. The caller is UI code, never
    /// an async task: a task should just drop its `McpHost`.
    pub fn close(mut self) {
        self.agents.set_door(None);
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from(CLOSE_WAIT_MAX));
        }
    }
}

impl Drop for McpHost {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            self.agents.set_door(None);
            // A plain drop may run inside a tokio runtime (a task's own session ending); never wait there.
            // Code that needs the socket gone by the time it returns calls `close` instead.
            runtime.shutdown_background();
        }
    }
}

/// The first window's number free in `dir`, held by the lock on its file as long as the file is open.
fn claim(dir: &Path) -> Result<(Window, File), HostError> {
    for window in Window::all() {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(window.lock(dir))
            .map_err(HostError::Folder)?;
        match file.try_lock() {
            Ok(()) => return Ok((window, file)),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(HostError::Folder(error)),
        }
    }
    Err(HostError::Full)
}

/// Takes connections until the runtime ends.
///
/// `_lock` is declared before `listener`, so it goes after it: the socket file is gone before another window may
/// claim its number.
async fn accept((face, sessions): (McpFace, Arc<Semaphore>), _lock: File, listener: Listener) {
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => match sessions.clone().try_acquire_owned() {
                Ok(permit) => {
                    let face = face.clone();
                    tokio::spawn(async move {
                        serve(&face, stream, &peer).await;
                        drop(permit);
                    });
                }
                Err(_) => marks::full(&peer),
            },
            Err(error) => {
                marks::not_accepted(&error);
                tokio::time::sleep(Duration::from(ACCEPT_PAUSE)).await;
            }
        }
    }
}

/// One connection's session, from its opening to its end.
async fn serve(face: &McpFace, stream: Stream, peer: &Peer) {
    marks::connected(peer);
    let (mut read, write) = tokio::io::split(stream.into_inner());
    match greeting::read(&mut read).await {
        Ok(Greeting::Plain(first)) => {
            let stream = tokio::io::join(io::Cursor::new(first).chain(read), write);
            marks::ended(peer, &face.serve(stream).await);
        }
        Ok(Greeting::Tile(token)) => {
            let held = match face.agents().hold(&token) {
                Ok(held) => held,
                Err(why) => return marks::refused(peer, why.text()),
            };
            let seat = held.seat.clone();
            // The end comes first: an agent that ended meanwhile neither joins nor makes one more call.
            tokio::select! {
                biased;
                () = held.ended() => marks::ended(peer, &Ok(())),
                how = face.serve_as(tokio::io::join(read, write), Some(seat)) => marks::ended(peer, &how),
            }
        }
        Err(error) => marks::refused(peer, refusal(error.kind())),
    }
}

/// Why a connection whose beginning could not be read, for `kind`, got no session.
pub(crate) fn refusal(kind: io::ErrorKind) -> &'static str {
    match kind {
        io::ErrorKind::TimedOut => "it sent no whole first line in time",
        io::ErrorKind::InvalidData => "its first line is not one of a tile",
        _ => "the connection was lost",
    }
}

/// Why the app takes no agents.
#[derive(Debug)]
pub enum HostError {
    /// The folder of the sockets cannot be used, or is not this user's.
    Folder(io::Error),
    /// Every window's number is taken.
    Full,
    /// The host's thread did not start.
    Thread(io::Error),
    /// The socket was not made.
    Listen(io::Error),
}

impl core::fmt::Display for HostError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Folder(error) => write!(f, "the folder of the sockets cannot be used: {error}"),
            Self::Full => write!(f, "{} windows take agents already", crate::WINDOWS_MAX),
            Self::Thread(error) => write!(f, "the thread for agents did not start: {error}"),
            Self::Listen(error) => write!(f, "the socket was not made: {error}"),
        }
    }
}

impl core::error::Error for HostError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Folder(error) | Self::Thread(error) | Self::Listen(error) => Some(error),
            Self::Full => None,
        }
    }
}
