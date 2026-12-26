//! The sockets of a running app: agents connect to the one of MCP, programs to the one of the command API (SCR-3), each to a
//! session of its own. Both have the same guards.

use crate::api_socket::{ApiDoor, PROGRAMS_MAX};
use crate::greeting::{self, Greeting};
use crate::marks;
use crate::outside::{OUTSIDE_SESSIONS_MAX, Outside, OutsideDoor};
use core::future::Future;
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{SystemTime, UNIX_EPOCH};
use sw_agent::Agents;
use sw_client::Window;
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

/// Serves an MCP face and the command API on two sockets of this PC that only its own user can open, on a thread of its own.
///
/// Dropping it closes the sockets and ends every session: their actors leave, and the approvals they wait for are
/// withdrawn. [`Self::close`] does the same but waits for the socket to actually unbind, which a plain drop does
/// not: call it where the caller needs `running` to stop seeing this window at once.
#[derive(Debug)]
pub struct McpHost {
    /// Taken by [`Self::close`] or, failing that, the drop.
    runtime: Option<Runtime>,
    window: Window,
    socket: PathBuf,
    api_socket: PathBuf,
    /// When the window last had the focus, since 1 January 1970 UTC, in milliseconds.
    focused: Arc<AtomicU64>,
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
        let (socket, api_socket) = (window.socket(dir), window.api_socket(dir));
        // A socket file that is still there is one of a window that crashed: the lock says no other holds it.
        let (listener, api_listener) = {
            let _in = runtime.enter();
            let listen = |socket: &Path| ww_local_socket::listen(socket, true).map_err(HostError::Listen);
            (listen(&socket)?, listen(&api_socket)?)
        };
        let door = OutsideDoor {
            face: face.clone(),
            outside,
            runtime: runtime.handle().clone(),
            sessions: Arc::new(Semaphore::new(OUTSIDE_SESSIONS_MAX)),
            open: Mutex::new(Weak::new()),
        };
        let agents = face.agents().clone();
        agents.set_door(Some(Arc::new(door)));
        let focused = Arc::new(AtomicU64::new(unix_now()));
        let lock = Arc::new(lock);
        let programs = ApiDoor::new(face.programs(), focused.clone());
        runtime.spawn(accept(McpDoor { face }, SESSIONS_MAX, lock.clone(), listener));
        runtime.spawn(accept(programs, PROGRAMS_MAX, lock, api_listener));
        marks::listening(window);
        Ok(Self {
            runtime: Some(runtime),
            window,
            socket,
            api_socket,
            focused,
            agents,
        })
    }

    /// The window's number, which `scopewright mcp --window` takes.
    pub fn window(&self) -> Window {
        self.window
    }

    /// The socket agents connect to.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The socket programs reach the command API on.
    pub fn api_socket(&self) -> &Path {
        &self.api_socket
    }

    /// Notes that the window has the focus: a program that names no window gets the one that had it last. Call it each frame
    /// it has.
    pub fn note_focus(&self) {
        self.focused.store(unix_now(), Ordering::Relaxed);
    }

    /// Closes the sockets and ends every session, waiting up to `CLOSE_WAIT_MAX` for the socket's thread to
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

/// Milliseconds since 1 January 1970 UTC; 0 on a clock set before that.
fn unix_now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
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

/// What a socket of the host serves: its accept loop, its guards and its places are the same for all.
pub(crate) trait Door: Clone + Send + Sync + 'static {
    /// One connection, from its opening to its end.
    fn serve(&self, stream: Stream, peer: Peer) -> impl Future<Output = ()> + Send;

    /// Turns a connection away for which there is no place. The socket takes no other meanwhile, so it must be quick.
    fn full(&self, stream: Stream, peer: Peer) -> impl Future<Output = ()> + Send;
}

/// Takes connections for `door` until the runtime ends, at most `places` at once.
///
/// `_lock` is declared before `listener`, so it goes after it: the last socket file is gone before another window may
/// claim its number.
async fn accept<D: Door>(door: D, places: usize, _lock: Arc<File>, listener: Listener) {
    let places = Arc::new(Semaphore::new(places));
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => match places.clone().try_acquire_owned() {
                Ok(permit) => {
                    let door = door.clone();
                    tokio::spawn(async move {
                        door.serve(stream, peer).await;
                        drop(permit);
                    });
                }
                Err(_) => door.full(stream, peer).await,
            },
            Err(error) => {
                marks::not_accepted(&error);
                tokio::time::sleep(Duration::from(ACCEPT_PAUSE)).await;
            }
        }
    }
}

/// Lets agents in to the MCP face.
#[derive(Clone)]
struct McpDoor {
    face: McpFace,
}

impl Door for McpDoor {
    async fn serve(&self, stream: Stream, peer: Peer) {
        let (face, peer) = (&self.face, &peer);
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

    async fn full(&self, _stream: Stream, peer: Peer) {
        marks::full(&peer);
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
