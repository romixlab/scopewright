//! A device whose talk with this app was recorded with a real server of an older wire_weaver, played back over a
//! WebSocket (DEV-1).
//!
//! A recording is text, a message per line: `app 04..` or `device 04..`, its kind and its bytes in hex, after a line
//! `connection` for each connection. What the app says must be as recorded, but for the token of its session. Of the
//! message that tells who runs the app only the kind is recorded.

use futures_util::{SinkExt as _, StreamExt as _};
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Error, Message};

/// The message kind of a hello.
const HELLO: u8 = 4;
/// The message kind that tells the device which program of whom connects.
const WHO: u8 = 6;
/// Where the session's token starts in a hello, its kind before it.
const TOKEN_AT: usize = 9;
/// How long the token is.
const TOKEN_LEN: usize = 8;

/// Who said a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    App,
    Device,
}

type Said = (By, Vec<u8>);

/// What the two sides of the connections said, as text.
#[derive(Debug, Clone, Default)]
pub struct Recording(Arc<Mutex<String>>);

impl Recording {
    fn add(&self, line: &str) {
        let mut text = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        text.push_str(line);
        text.push('\n');
    }

    fn said(&self, by: By, bytes: &[u8]) {
        let mut line = String::from(if by == By::App { "app " } else { "device " });
        for byte in known(bytes) {
            write!(line, "{byte:02x}").expect("text takes it");
        }
        self.add(&line);
    }

    /// The recording so far.
    #[must_use]
    pub fn text(&self) -> String {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// The token in the hello `message`, `None` for another message.
fn token(message: &[u8]) -> Option<&[u8]> {
    if message.first() != Some(&HELLO) {
        return None;
    }
    message.get(TOKEN_AT..TOKEN_AT + TOKEN_LEN)
}

/// Puts `new` in every place of `message` where `old` stands.
fn swap(message: &mut [u8], old: &[u8], new: &[u8]) {
    if old.is_empty() {
        return;
    }
    for at in 0..message.len() {
        if let Some(found) = message.get_mut(at..at + old.len()).filter(|found| *found == old) {
            found.copy_from_slice(new);
        }
    }
}

/// `message` as it is recorded: who runs the app is not.
fn known(message: &[u8]) -> &[u8] {
    if message.first() == Some(&WHO) { &message[..1] } else { message }
}

/// The connections of `recording`.
fn connections(recording: &str) -> VecDeque<VecDeque<Said>> {
    let mut all = VecDeque::new();
    for line in recording.lines() {
        let (by, bytes) = match line.split_once(' ') {
            None => {
                all.push_back(VecDeque::new());
                continue;
            }
            Some(("app", bytes)) => (By::App, bytes),
            Some((_, bytes)) => (By::Device, bytes),
        };
        let byte = |at: usize| u8::from_str_radix(&bytes[at..at + 2], 16).expect("two hex digits a byte");
        let bytes = (0..bytes.len()).step_by(2).map(byte).collect();
        all.back_mut().expect("a connection starts it").push_back((by, bytes));
    }
    all
}

/// A device on an address of this PC that plays a recording back, or stands before a real one and records.
pub struct RecordedDevice {
    at: SocketAddr,
    /// Why the app's side differed from the recording.
    differs: Arc<Mutex<Option<String>>>,
    serving: JoinHandle<()>,
}

impl Drop for RecordedDevice {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

impl RecordedDevice {
    /// Plays `recording` back on the running tokio runtime.
    ///
    /// # Panics
    ///
    /// When it is no recording, or no port could be had.
    #[must_use]
    pub fn plays(recording: &str) -> Self {
        let mut connections = connections(recording);
        let differs = Arc::new(Mutex::new(None));
        let told = differs.clone();
        Self::serve(differs, async move |stream| {
            let Some(said) = connections.pop_front() else {
                note(&told, "the app connected once more than recorded".to_owned());
                return;
            };
            if let Err(why) = play(stream, said).await {
                note(&told, why);
            }
        })
    }

    /// Stands before the device at `url` and writes down what both say.
    ///
    /// # Panics
    ///
    /// When no port could be had.
    #[must_use]
    pub fn records(url: String) -> (Self, Recording) {
        let recording = Recording::default();
        let into = recording.clone();
        let device = Self::serve(Arc::default(), async move |stream| {
            into.add("connection");
            // the recording shows how far it came
            pass_on(stream, &url, &into).await.ok();
        });
        (device, recording)
    }

    fn serve(differs: Arc<Mutex<Option<String>>>, mut each: impl AsyncFnMut(TcpStream) + 'static) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
        let at = listener.local_addr().expect("a bound listener");
        listener.set_nonblocking(true).expect("a listener that does not block");
        let listener = tokio::net::TcpListener::from_std(listener).expect("a listener of the runtime");
        let serving = tokio::task::spawn_local(async move {
            while let Ok((stream, _)) = listener.accept().await {
                each(stream).await;
            }
        });
        Self { at, differs, serving }
    }

    /// The address a client connects to.
    #[must_use]
    pub fn url(&self) -> String {
        format!("ws://{}/ww", self.at)
    }

    /// The first thing the app said that is not in the recording.
    #[must_use]
    pub fn difference(&self) -> Option<String> {
        self.differs.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

fn note(differs: &Mutex<Option<String>>, why: String) {
    differs.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(why);
}

/// Answers one connection as `said` tells; why it could not.
async fn play(stream: TcpStream, mut said: VecDeque<Said>) -> Result<(), String> {
    let mut socket = tokio_tungstenite::accept_async(stream).await.map_err(|error| error.to_string())?;
    let mut recorded = Vec::new();
    let mut session = Vec::new();
    loop {
        while let Some((_, mut answer)) = said.pop_front_if(|(by, _)| *by == By::Device) {
            swap(&mut answer, &recorded, &session);
            // a client that left takes no answer, and what it said is compared all the same
            socket.send(Message::Binary(answer.into())).await.ok();
        }
        let Some(message) = next(&mut socket).await else { return Ok(()) };
        let Some((_, mut expected)) = said.pop_front() else {
            return Err(format!("the app said {message:02x?} after the end of the recording"));
        };
        if let (Some(heard), Some(expected)) = (token(&message), token(&expected)) {
            (session, recorded) = (heard.to_vec(), expected.to_vec());
        }
        swap(&mut expected, &recorded, &session);
        let heard = known(&message);
        if heard != expected {
            return Err(format!("the app said {heard:02x?}, recorded is {expected:02x?}"));
        }
    }
}

/// The next message of the app; `None` once it left.
async fn next(socket: &mut WebSocketStream<TcpStream>) -> Option<Vec<u8>> {
    loop {
        match socket.next().await?.ok()? {
            Message::Binary(bytes) => return Some(bytes.to_vec()),
            Message::Close(_) => return None,
            _ => {}
        }
    }
}

/// Passes each message of one connection on to the device at `url` and back, and writes it down.
async fn pass_on(stream: TcpStream, url: &str, recording: &Recording) -> Result<(), Error> {
    let mut app = tokio_tungstenite::accept_async(stream).await?;
    let (mut device, _) = tokio_tungstenite::connect_async(url).await?;
    loop {
        let (by, message) = tokio::select! {
            message = app.next() => (By::App, message),
            message = device.next() => (By::Device, message),
        };
        let Some(message) = message else { return Ok(()) };
        let message = message?;
        if let Message::Binary(bytes) = &message {
            recording.said(by, bytes);
        }
        match by {
            By::App => device.send(message).await?,
            By::Device => app.send(message).await?,
        }
    }
}
