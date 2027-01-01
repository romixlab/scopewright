//! The bridge from stdio to a running app's socket, for an agent that starts its MCP server as a program.

use crate::greeting;
use crate::handshake::{self, MeetError};
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use sw_agent::{ADDRESS_VARIABLE, TILE_VARIABLE, Token, WINDOW_VARIABLE};
use sw_client::{VariableError, Window, addressed, socket_dir, variable};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _, copy};
use tokio::net::TcpStream;
use tokio::time::timeout;
use ww_local_socket::Stream;
use ww_si::Secs;

/// How long the app on another PC may take to answer.
const CONNECT_WAIT_MAX: Secs<u32> = Secs::new(10);

/// Bridges this process's stdin and stdout to the running app until the agent closes stdin: to window `window`, or
/// to the lowest-numbered one that answers.
///
/// An agent in a tile of the app has the window and the tile's token in its environment: without `window` the bridge goes
/// to that window, and it tells the app the token. Another `window` than that one is reached as by an agent of no tile.
///
/// An agent that a tile started on another PC (AI-32) has the app's address there in place of the window.
///
/// # Errors
///
/// When no window answers, or it closes before the agent does; when stdin ends before a byte came; when a variable of the environment is not what the app set.
pub fn stdio(window: Option<Window>) -> Result<(), BridgeError> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(BridgeError::Lost)?;
    let ended = runtime.block_on(own_bridge(window, tokio::io::stdin(), tokio::io::stdout()));
    // A read of stdin cannot be cancelled: its thread ends with the process.
    runtime.shutdown_background();
    ended
}

/// [stdio] over `input` and `output`: the app, the window and the tile are found in the environment as it finds them.
///
/// # Errors
///
/// As [stdio].
pub async fn own_bridge<I, O>(window: Option<Window>, input: I, output: O) -> Result<(), BridgeError>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
{
    let own = own_window()?;
    let token = variable(TILE_VARIABLE, Token::parse)?;
    if let Some(address) = own_address()?.filter(|_| window.is_none()) {
        let token = token.ok_or(BridgeError::Variable(TILE_VARIABLE))?;
        return far_bridge(address, token, input, output).await;
    }
    let dir = socket_dir().map_err(BridgeError::Folder)?;
    bridge(&dir, addressed(window, (own, token)), input, output).await
}

/// Whether the environment names the app to go to, as in a tile of it: then no window is chosen.
///
/// # Errors
///
/// When a variable of the environment is not what the app set.
pub fn is_in_tile() -> Result<bool, BridgeError> {
    Ok(own_window()?.is_some() || own_address()?.is_some())
}

/// The window of the tile this process runs in.
fn own_window() -> Result<Option<Window>, VariableError> {
    variable(WINDOW_VARIABLE, |text| text.parse().ok())
}

/// Where the app of the tile listens, for a tile that started this process on another PC.
fn own_address() -> Result<Option<SocketAddr>, VariableError> {
    variable(ADDRESS_VARIABLE, |text| text.parse().ok())
}

/// [stdio] over `input` and `output` to a socket in `dir`, for the agent of the tile that has `token`.
///
/// The end of `input` ends the bridge at once, as MCP closes a stdio server; answers still on their way are lost.
///
/// # Errors
///
/// As [stdio].
pub async fn bridge<I, O>(dir: &Path, (window, token): (Option<Window>, Option<Token>), input: I, output: O) -> Result<(), BridgeError>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
{
    let stream = open(dir, window).await?.into_inner();
    carry(stream, token, input, output).await
}

/// [stdio] over `input` and `output` to the app of another PC at `address`, for the agent of the tile that has `token`.
///
/// # Errors
///
/// As [stdio].
pub async fn far_bridge<I, O>(address: SocketAddr, token: Token, input: I, output: O) -> Result<(), BridgeError>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
{
    let connecting = timeout(CONNECT_WAIT_MAX.into(), TcpStream::connect(address)).await;
    let far = |error| BridgeError::Far(address, error);
    let mut stream = connecting.map_err(|late| far(late.into()))?.map_err(far)?;
    // Only a delay is lost without it.
    let _no_delay = stream.set_nodelay(true);
    handshake::meet_app(&mut stream, &token).await.map_err(|why| match why {
        MeetError::Lost(error) => BridgeError::Lost(error),
        MeetError::Closed => BridgeError::Closed,
        MeetError::Unproven => BridgeError::Stranger(address),
    })?;
    carry(stream, None, input, output).await
}

/// Says `token` to the app at the other end of `stream`, then copies both ways until one ends.
async fn carry<I, O>(stream: impl AsyncRead + AsyncWrite, token: Option<Token>, mut input: I, mut output: O) -> Result<(), BridgeError>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
{
    let (mut from_app, mut to_app) = tokio::io::split(stream);
    if let Some(token) = token {
        to_app.write_all(&greeting::line(&token)).await.map_err(BridgeError::Lost)?;
    }
    tokio::select! {
        sent = copy(&mut input, &mut to_app) => match sent.map_err(BridgeError::Lost)? {
            0 => Err(BridgeError::Unasked),
            _ => Ok(()),
        },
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
    /// The app of another PC does not answer at this address.
    Far(SocketAddr, io::Error),
    /// What answers at this address is not the app that started the agent. It was told nothing of the agent.
    Stranger(SocketAddr),
    /// Stdin ended before a byte came: this process was started without the agent's end of it.
    Unasked,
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
            Self::Far(address, error) => {
                write!(
                    f,
                    "Scopewright does not answer at {address}: {error}. A firewall or the tailnet's rules may be in the way"
                )
            }
            Self::Stranger(address) => write!(f, "what answers at {address} is not the Scopewright that started this agent"),
            Self::Unasked => write!(
                f,
                "stdin ended before the agent sent anything: start this with a pipe on its input. PowerShell over ssh \
                 may hand none on: there use `cmd /c scopewright mcp`"
            ),
            Self::Closed => write!(f, "Scopewright closed the connection"),
            Self::Lost(error) => write!(f, "the connection to Scopewright was lost: {error}"),
        }
    }
}

impl From<VariableError> for BridgeError {
    fn from(error: VariableError) -> Self {
        Self::Variable(error.0)
    }
}

impl core::error::Error for BridgeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Folder(error) | Self::Connect(error) | Self::Far(_, error) | Self::Lost(error) => Some(error),
            Self::Variable(_) | Self::NoWindow(_) | Self::Stranger(_) | Self::Unasked | Self::Closed => None,
        }
    }
}
