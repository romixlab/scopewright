//! Finds the window a program means and opens a [Client] to it.

use crate::client::{Client, Wire};
use crate::hello::{self, Answer, Hello, HelloError, MESSAGE_LEN_MAX, Refusal};
use crate::tile::{TILE_VARIABLE, VariableError, WINDOW_VARIABLE, addressed, variable};
use crate::{TileToken, Window, socket_dir};
use core::fmt::{Display, Formatter};
use core::time::Duration;
use futures_util::future::join_all;
use futures_util::io::AsyncWriteExt as _;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use sw_api::SCOPEWRIGHT_API_WIRE_VERSION;
use tokio::time::timeout;
use wire_weaver::ww_version::WireVersion;
use wire_weaver_client::hub::HubMode;
use wire_weaver_client::{ClientMeta, StreamOpener};
use ww_local_socket::Stream;
use ww_si::Millis;

/// How long a window may take to answer a hello.
const ANSWER_WAIT_MAX: Millis<u32> = Millis::new(5_000);

/// How long the connection of the command API may take to open once the window took the program.
const LINK_WAIT_MAX: Millis<u32> = Millis::new(10_000);

/// Which window a program connects to, and as whom.
#[derive(Debug, Clone)]
pub struct Options {
    name: String,
    version: String,
    project: Option<String>,
    window: Option<Window>,
    dir: Option<PathBuf>,
    tile: Tile,
}

/// Where the program's tile is read from.
#[derive(Debug, Clone)]
enum Tile {
    /// The environment, as the app sets it in a tile.
    Environment,
    /// These values.
    Given(Option<Window>, Option<TileToken>),
}

impl Options {
    /// Connects as `name`, which the person reads in the app: to the window of the program's tile, else to the one that had the
    /// focus last.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            version: String::new(),
            project: None,
            window: None,
            dir: None,
            tile: Tile::Environment,
        }
    }

    /// The program's own version, shown beside its name.
    #[must_use]
    pub fn version(mut self, version: &str) -> Self {
        version.clone_into(&mut self.version);
        self
    }

    /// Calls go to the open project of this name or number, and to a window where it is open.
    #[must_use]
    pub fn project(mut self, project: &str) -> Self {
        self.project = Some(project.to_owned());
        self
    }

    /// Connects to this window. In another window than its tile's, the program is not the tile's agent.
    #[must_use]
    pub fn window(mut self, window: Window) -> Self {
        self.window = Some(window);
        self
    }

    /// Looks for the sockets in `dir` in place of [socket_dir].
    #[must_use]
    pub fn in_dir(mut self, dir: PathBuf) -> Self {
        self.dir = Some(dir);
        self
    }

    /// Runs in the tile of `token` in `window`, whatever the environment says; with neither, in none.
    #[must_use]
    pub fn in_tile(mut self, window: Option<Window>, token: Option<TileToken>) -> Self {
        self.tile = Tile::Given(window, token);
        self
    }

    /// The window to go to, and the token to bring there.
    fn addressed(&self) -> Result<(Option<Window>, Option<TileToken>), VariableError> {
        let own = match &self.tile {
            Tile::Given(window, token) => (*window, token.clone()),
            Tile::Environment => (variable(WINDOW_VARIABLE, |text| text.parse().ok())?, variable(TILE_VARIABLE, TileToken::parse)?),
        };
        let (window, token) = addressed(self.window, own);
        // Without its window nobody knows whose token it is, so nobody is told it.
        Ok((window, token.filter(|_| window.is_some())))
    }
}

/// The versions of one side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Versions {
    /// Its own version; empty when it names none.
    pub version: String,
    /// The wire version of the command API it speaks.
    pub wire: WireVersion,
}

impl Display for Versions {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        if !self.version.is_empty() {
            write!(f, "version {}, ", self.version)?;
        }
        write!(f, "command API {}", self.wire)
    }
}

/// Why there is no connection.
#[derive(Debug)]
pub enum ConnectError {
    /// The folder of the sockets cannot be used.
    Folder(io::Error),
    /// The environment of the program's tile is damaged.
    Variable(VariableError),
    /// No window answers, or not the one asked for.
    NoWindow(Option<Window>),
    /// A window's socket did not let this program in.
    Connect(io::Error),
    /// The hello could not be said or its answer not read.
    Hello(HelloError),
    /// The window did not answer in time.
    Slow(Window),
    /// The window does not take this program.
    Refused(Window, Refusal),
    /// The app speaks another command API than this program.
    Versions {
        /// The program's own.
        program: Versions,
        /// The app's.
        app: Versions,
    },
    /// The window took the program, but the connection did not open.
    Link(Box<dyn core::error::Error + Send + Sync>),
}

impl Display for ConnectError {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Folder(error) => write!(f, "the folder of Scopewright's sockets cannot be used: {error}"),
            Self::Variable(error) => write!(f, "{error}"),
            Self::NoWindow(None) => f.write_str("no running Scopewright takes programs: start the app first"),
            Self::NoWindow(Some(window)) => write!(f, "no running Scopewright takes programs as window {window}"),
            Self::Connect(error) => write!(f, "Scopewright's socket did not open: {error}"),
            Self::Hello(error) => write!(f, "Scopewright and this program did not understand each other: {error}"),
            Self::Slow(window) => write!(f, "window {window} of Scopewright does not answer"),
            Self::Refused(window, why) => write!(f, "window {window} of Scopewright does not take this program: {why}"),
            Self::Versions { program, app } => {
                write!(f, "this program ({program}) does not fit the running Scopewright ({app}): update the older one")
            }
            Self::Link(error) => write!(f, "the connection to Scopewright did not open: {error}"),
        }
    }
}

impl core::error::Error for ConnectError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Folder(error) | Self::Connect(error) => Some(error),
            Self::Variable(error) => Some(error),
            Self::Hello(error) => Some(error),
            Self::Link(error) => Some(&**error),
            Self::NoWindow(_) | Self::Slow(_) | Self::Refused(..) | Self::Versions { .. } => None,
        }
    }
}

/// A window that would take the program.
struct Found {
    window: Window,
    stream: Stream,
    app: Versions,
    /// When it last had the focus, since 1 January 1970 UTC.
    focused: Millis<u64>,
}

/// Connects to a running app as `options` say. It runs on a tokio runtime with I/O and time.
///
/// The window is the one asked for, else the one of the program's tile. Else it is the window that had the focus last, of those
/// where the project is open and whose version fits.
///
/// # Errors
///
/// When no window answers, none takes the program, or none speaks its version of the command API: [ConnectError::Versions] names
/// both versions.
pub async fn connect(options: &Options) -> Result<Client, ConnectError> {
    let dir = match &options.dir {
        Some(dir) => dir.clone(),
        None => socket_dir().map_err(ConnectError::Folder)?,
    };
    let (window, tile) = options.addressed().map_err(ConnectError::Variable)?;
    let hello = Hello {
        wire: SCOPEWRIGHT_API_WIRE_VERSION,
        name: options.name.clone(),
        version: options.version.clone(),
        tile,
        project: options.project.clone(),
    };
    let text = hello.to_text().map_err(ConnectError::Hello)?;
    let windows = Window::all().filter(|one| window.is_none_or(|window| window == *one));
    let looks = join_all(windows.map(|one| {
        let (socket, text) = (one.api_socket(&dir), text.as_str());
        async move {
            let looked = timeout(ANSWER_WAIT_MAX.into(), look(one, &socket, text)).await;
            looked.unwrap_or(Err(ConnectError::Slow(one)))
        }
    }));
    let found = chosen(looks.await, &hello).map_err(|why| why.unwrap_or(ConnectError::NoWindow(window)))?;
    enter(found, &hello).await
}

/// Says the hello `text` to `window` at `socket`; `None` when nobody listens there.
async fn look(window: Window, socket: &std::path::Path, text: &str) -> Result<Option<Found>, ConnectError> {
    let mut stream = match ww_local_socket::connect(socket).await {
        Ok((stream, _)) => stream,
        // No such window, or the socket file of one that crashed.
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => return Ok(None),
        Err(error) => return Err(ConnectError::Connect(error)),
    };
    // A full window answers without reading, so a failed write may still have an answer.
    let said = async {
        stream.write_all(text.as_bytes()).await?;
        stream.flush().await
    };
    let said = said.await;
    let answer = match (Answer::read(&mut stream).await, said) {
        (Ok(answer), _) => answer,
        (Err(_), Err(error)) => return Err(ConnectError::Hello(HelloError::Lost(error))),
        (Err(error), Ok(())) => return Err(ConnectError::Hello(error)),
    };
    let focused = answer.outcome.map_err(|why| ConnectError::Refused(window, why))?;
    let app = Versions { version: answer.app_version, wire: answer.wire };
    Ok(Some(Found { window, stream, app, focused }))
}

/// The window to take of what each said to `hello`: of those that fit, the one with the last focus. Else why none does; `None`
/// when no window is there.
fn chosen(looks: Vec<Result<Option<Found>, ConnectError>>, hello: &Hello) -> Result<Found, Option<ConnectError>> {
    let (mut found, mut why): (Option<Found>, Option<ConnectError>) = (None, None);
    for look in looks {
        let error = match look {
            Ok(None) => continue,
            Ok(Some(new)) if new.app.wire.same_line(&hello.wire) => {
                if found.as_ref().is_none_or(|old| old.focused.get() < new.focused.get()) {
                    found = Some(new);
                }
                continue;
            }
            Ok(Some(other)) => versions(hello, other.app),
            Err(error) => error,
        };
        // That a project is not open in one window says the least: the reason of another window may be why it was not found.
        if why.is_none() || matches!(why, Some(ConnectError::Refused(_, Refusal::Project))) {
            why = Some(error);
        }
    }
    found.ok_or(why)
}

/// The refusal of `app` by the program of `hello`.
fn versions(hello: &Hello, app: Versions) -> ConnectError {
    let program = Versions { version: hello.version.clone(), wire: hello.wire };
    ConnectError::Versions { program, app }
}

/// Takes the window: its actors take the program in, then the command API runs on the same stream.
async fn enter(found: Found, hello: &Hello) -> Result<Client, ConnectError> {
    let Found { window, mut stream, app, .. } = found;
    let taken = async {
        hello::write_go(&mut stream).await?;
        Answer::read(&mut stream).await
    };
    let taken = timeout(ANSWER_WAIT_MAX.into(), taken).await;
    let answer = taken.map_err(|_late| ConnectError::Slow(window))?.map_err(ConnectError::Hello)?;
    answer.outcome.map_err(|why| ConnectError::Refused(window, why))?;
    let meta = ClientMeta::new().program(hello.name.as_str()).app_version(hello.version.as_str());
    let opener = once(&format!("window {window} of Scopewright"), stream);
    let config = |config: wire_weaver_client::ClientConfig| {
        // the stream is the only way there: no hub shares it
        config
            .hub(HubMode::Direct)
            .stream(opener.clone())
            .max_message_len(MESSAGE_LEN_MAX)
            .client_meta(meta.clone())
    };
    let opened = timeout(Duration::from(LINK_WAIT_MAX), Wire::config(config).connect()).await;
    let wire = opened.map_err(|_late| ConnectError::Slow(window))?.map_err(|error| {
        let mut causes = error.chain().filter_map(|cause| cause.downcast_ref::<wire_weaver_client::Error>());
        if causes.any(wire_weaver_client::Error::is_incompatible) {
            versions(hello, app.clone())
        } else {
            ConnectError::Link(error.into())
        }
    })?;
    Ok(Client::new(wire, window, &app.version))
}

/// Hands `stream` out once: a connection that is over is not opened again on it.
fn once(shown: &str, stream: Stream) -> StreamOpener {
    let held = Mutex::new(Some(stream));
    StreamOpener::new(shown, move || {
        let stream = held.lock().unwrap_or_else(PoisonError::into_inner).take();
        async move { stream.ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "the connection to Scopewright is over")) }
    })
}

#[cfg(test)]
mod tests {
    use super::{ConnectError, Options, Versions, WireVersion};
    use crate::{TileToken, Window};

    const TOKEN: &str = "000102030405060708090a0b0c0d0eff";

    #[test]
    fn a_token_without_its_window_is_told_nobody() {
        let options = Options::new("x").in_tile(None, TileToken::parse(TOKEN));
        assert_eq!(options.addressed(), Ok((None, None)));
        let options = Options::new("x").in_tile(Window::new(2), TileToken::parse(TOKEN));
        assert_eq!(options.addressed(), Ok((Window::new(2), TileToken::parse(TOKEN))));
    }

    #[test]
    fn a_refusal_by_version_names_both() {
        let program = Versions { version: String::new(), wire: WireVersion::new(0, 0) };
        let app = Versions { version: "9.1.0".to_owned(), wire: WireVersion::new(4, 2) };
        let text = ConnectError::Versions { program, app }.to_string();
        assert!(text.contains("w0.0") && text.contains("9.1.0") && text.contains("w4.2"), "{text}");
    }
}
