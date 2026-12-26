//! The bridge from stdio to a running app's socket, for an agent that starts its MCP server as a program.

use crate::greeting;
use crate::handshake::{self, MeetError};
use crate::window::{Window, socket_dir};
use std::ffi::OsString;
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use sw_agent::{ADDRESS_VARIABLE, TILE_VARIABLE, Token, WINDOW_VARIABLE};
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
    let own = variable(WINDOW_VARIABLE, |text| text.parse().ok())?;
    let token = variable(TILE_VARIABLE, Token::parse)?;
    let far = variable(ADDRESS_VARIABLE, |text| text.parse().ok())?.filter(|_| window.is_none());
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(BridgeError::Lost)?;
    let (input, output) = (tokio::io::stdin(), tokio::io::stdout());
    let ended = if let Some(address) = far {
        let token = token.ok_or(BridgeError::Variable(TILE_VARIABLE))?;
        runtime.block_on(far_bridge(address, token, input, output))
    } else {
        let dir = socket_dir().map_err(BridgeError::Folder)?;
        runtime.block_on(bridge(&dir, addressed(window, (own, token)), input, output))
    };
    // A read of stdin cannot be cancelled: its thread ends with the process.
    runtime.shutdown_background();
    ended
}

/// Where the bridge goes and as whose agent: `given` is the window asked for, `own` that of the agent's tile. The `token`
/// means nothing to another window than the tile's, so it is not told there.
fn addressed(given: Option<Window>, (own, token): (Option<Window>, Option<Token>)) -> (Option<Window>, Option<Token>) {
    match given {
        Some(other) if own != Some(other) => (given, None),
        _ => (own, token),
    }
}

/// What `read` makes of the environment variable `name`; `None` when it is not set.
fn variable<T>(name: &'static str, read: impl FnOnce(&str) -> Option<T>) -> Result<Option<T>, BridgeError> {
    value(name, std::env::var_os(name), read)
}

/// What `read` makes of `text`, the value of the variable `name`. An empty one is not set, nor is the text `$NAME`: an
/// agent whose settings name the variable, as Gemini's do, hands that on where it runs in no tile.
fn value<T>(name: &'static str, text: Option<OsString>, read: impl FnOnce(&str) -> Option<T>) -> Result<Option<T>, BridgeError> {
    let is_set = |text: &OsString| !text.is_empty() && text.to_str().and_then(|text| text.strip_prefix('$')) != Some(name);
    let Some(text) = text.filter(is_set) else { return Ok(None) };
    text.to_str().and_then(read).map(Some).ok_or(BridgeError::Variable(name))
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

impl core::error::Error for BridgeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Folder(error) | Self::Connect(error) | Self::Far(_, error) | Self::Lost(error) => Some(error),
            Self::Variable(_) | Self::NoWindow(_) | Self::Stranger(_) | Self::Unasked | Self::Closed => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BridgeError, addressed, value};
    use crate::window::Window;
    use sw_agent::{TILE_VARIABLE, Token, WINDOW_VARIABLE};

    /// Where a bridge started with these values of its two variables goes, and as whose agent.
    fn started(window: &str, tile: &str) -> Result<(Option<Window>, Option<Token>), BridgeError> {
        let own = value(WINDOW_VARIABLE, Some(window.into()), |text| text.parse().ok())?;
        Ok(addressed(None, (own, value(TILE_VARIABLE, Some(tile.into()), Token::parse)?)))
    }

    #[test]
    fn variables_left_as_their_names_or_empty_are_an_agent_of_no_tile() {
        let plain = (None, None);
        let named = started("$SCOPEWRIGHT_WINDOW", "$SCOPEWRIGHT_TILE").expect("as Gemini hands them on");
        assert_eq!(named, plain);
        assert_eq!(started("", "").expect("not set"), plain);
        let swapped = started("$SCOPEWRIGHT_TILE", "");
        assert!(
            matches!(swapped, Err(BridgeError::Variable(WINDOW_VARIABLE))),
            "another variable's name: {swapped:?}"
        );
        let cut = started("", "0303");
        assert!(matches!(cut, Err(BridgeError::Variable(TILE_VARIABLE))), "a token cut short: {cut:?}");
    }

    #[test]
    fn the_token_goes_to_the_tiles_own_window_alone() {
        let (one, two) = (Window::new(1), Window::new(2));
        let token = Some(Token::new([5; 16]));
        assert_eq!(addressed(None, (two, token.clone())), (two, token.clone()));
        assert_eq!(addressed(two, (two, token.clone())), (two, token.clone()), "asked for by its number");
        assert_eq!(addressed(one, (two, token)), (one, None), "another window");
        assert_eq!(addressed(one, (None, None)), (one, None), "an agent of no tile");
    }
}
