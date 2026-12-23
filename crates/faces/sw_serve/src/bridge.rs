//! The bridge from stdio to a running app's socket, for an agent that starts its MCP server as a program.

use crate::greeting;
use crate::window::{Window, socket_dir};
use std::io;
use std::path::Path;
use sw_agent::{TILE_VARIABLE, Token, WINDOW_VARIABLE};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _, copy};
use ww_local_socket::Stream;

/// Bridges this process's stdin and stdout to the running app until the agent closes stdin: to window `window`, or
/// to the lowest-numbered one that answers.
///
/// An agent in a tile of the app has the window and the tile's token in its environment: without `window` the bridge goes
/// to that window, and it tells the app the token.
///
/// # Errors
///
/// When no window answers, or it closes before the agent does; when a variable of the environment is not what the app set.
pub fn stdio(window: Option<Window>) -> Result<(), BridgeError> {
    let window = match window {
        None => variable(WINDOW_VARIABLE, |text| text.parse().ok())?,
        given => given,
    };
    let token = variable(TILE_VARIABLE, Token::parse)?;
    let dir = socket_dir().map_err(BridgeError::Folder)?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(BridgeError::Lost)?;
    let ended = runtime.block_on(bridge(&dir, (window, token), tokio::io::stdin(), tokio::io::stdout()));
    // A read of stdin cannot be cancelled: its thread ends with the process.
    runtime.shutdown_background();
    ended
}

/// What `read` makes of the environment variable `name`; `None` when it is not set.
fn variable<T>(name: &'static str, read: impl FnOnce(&str) -> Option<T>) -> Result<Option<T>, BridgeError> {
    let Some(text) = std::env::var_os(name) else { return Ok(None) };
    text.to_str().and_then(read).map(Some).ok_or(BridgeError::Variable(name))
}

/// [stdio] over `input` and `output` to a socket in `dir`, for the agent of the tile that has `token`.
///
/// The end of `input` ends the bridge at once, as MCP closes a stdio server; answers still on their way are lost.
///
/// # Errors
///
/// As [stdio].
pub async fn bridge<I, O>(
    dir: &Path,
    (window, token): (Option<Window>, Option<Token>),
    mut input: I,
    mut output: O,
) -> Result<(), BridgeError>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
{
    let stream = open(dir, window).await?.into_inner();
    let (mut from_app, mut to_app) = tokio::io::split(stream);
    if let Some(token) = token {
        to_app.write_all(&greeting::line(&token)).await.map_err(BridgeError::Lost)?;
    }
    tokio::select! {
        sent = copy(&mut input, &mut to_app) => sent.map(drop).map_err(BridgeError::Lost),
        answered = copy(&mut from_app, &mut output) => Err(answered.map_or_else(BridgeError::Lost, |_| BridgeError::Closed)),
    }
}

/// A connection to `window` in `dir`, or to the first that answers.
async fn open(dir: &Path, window: Option<Window>) -> Result<Stream, BridgeError> {
    let windows = Window::all().filter(|one| window.is_none_or(|window| window == *one));
    for one in windows {
        match ww_local_socket::connect(&one.socket(dir)).await {
            Ok((stream, _)) => return Ok(stream),
            // No such window, or the socket file of one that crashed.
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => {}
            Err(error) => return Err(BridgeError::Connect(error)),
        }
    }
    Err(BridgeError::NoWindow(window))
}

/// Why the bridge ended badly.
#[derive(Debug)]
pub enum BridgeError {
    /// The folder of the sockets cannot be used.
    Folder(io::Error),
    /// The environment variable of this name does not hold what the app puts there.
    Variable(&'static str),
    /// No window answers, or not the one asked for.
    NoWindow(Option<Window>),
    /// A window's socket did not let this process in.
    Connect(io::Error),
    /// The window closed.
    Closed,
    /// A read or a write failed.
    Lost(io::Error),
}

impl core::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Folder(error) => write!(f, "the folder of the sockets cannot be used: {error}"),
            Self::Variable(name) => write!(f, "{name} is not as Scopewright set it: start the agent again from its tile"),
            Self::NoWindow(None) => write!(f, "no running Scopewright takes agents: start the app first"),
            Self::NoWindow(Some(window)) => write!(f, "no running Scopewright takes agents as window {window}"),
            Self::Connect(error) => write!(f, "Scopewright's socket did not open: {error}"),
            Self::Closed => write!(f, "Scopewright closed the connection"),
            Self::Lost(error) => write!(f, "the connection to Scopewright was lost: {error}"),
        }
    }
}

impl core::error::Error for BridgeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Folder(error) | Self::Connect(error) | Self::Lost(error) => Some(error),
            Self::Variable(_) | Self::NoWindow(_) | Self::Closed => None,
        }
    }
}
