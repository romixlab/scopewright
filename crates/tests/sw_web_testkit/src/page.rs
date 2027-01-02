//! A start page on an address of this PC, with the device behind it.

use crate::Seen;
use exact_units::Secs;
use futures_util::{SinkExt as _, StreamExt as _};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use wire_weaver_client::in_process::RawHost;

/// The public site, which a page of the test replaces by the test's own.
const SITE: &str = "https://scopewright.vhrd.tech";

/// The start page of a Portwright dongle.
const DONGLE: &str = include_str!("dongle.html");

/// The heads a Portwright dongle answers its start page with.
const DONGLE_HEAD: &str = "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
    Content-Security-Policy: default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; \
    script-src 'unsafe-inline' 'wasm-unsafe-eval' https://scopewright.vhrd.tech; \
    style-src 'unsafe-inline' https://scopewright.vhrd.tech; \
    img-src data: blob: https://scopewright.vhrd.tech; font-src https://scopewright.vhrd.tech; \
    worker-src blob:; connect-src ws: https://scopewright.vhrd.tech\r\n";

const HARNESS: &str = include_str!("harness.js");

/// The bytes of a request's head at most.
const HEAD_MAX: usize = 16 * 1024;

/// How long a page may take for a picture of its canvas.
const PICTURE_PATIENCE: Secs<u32> = Secs::new(20);

/// Which start page the browser gets.
#[derive(Clone, Debug)]
pub enum Front {
    /// The app's own, `run/index.html` of the bundle, at the address `/run/`.
    Site(String),
    /// A Portwright dongle's.
    Dongle,
}

/// How a page is served.
#[derive(Clone, Debug)]
pub struct Start {
    /// The start page.
    pub front: Front,
    /// The address of this PC it is served on.
    pub ip: IpAddr,
    /// Where the bundle is served.
    pub bundle: SocketAddr,
    /// The in-process device behind `/ww`.
    pub device: Option<String>,
    /// Moves the pointer over the app, so that it draws every frame.
    pub busy: bool,
    /// JavaScript that runs before the page's own scripts: what the browser keeps for the page, or lacks.
    pub before: &'static str,
}

/// A served start page and what its harness told.
pub struct Page {
    address: SocketAddr,
    /// Where on it the page is.
    path: &'static str,
    shared: Arc<Shared>,
    /// Ends the server when dropped.
    _stop: oneshot::Sender<()>,
}

struct Shared {
    html: String,
    head: &'static str,
    device: Option<String>,
    seen: Mutex<Seen>,
    told: Condvar,
    from_device: AtomicU64,
    /// Asks something of the page's harness, in its words.
    ask: Mutex<Option<mpsc::UnboundedSender<String>>>,
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Page {
    /// Serves the page, on a thread of its own.
    ///
    /// # Panics
    ///
    /// When no port could be had.
    #[must_use]
    pub fn start(start: Start) -> Self {
        let site = format!("http://{}", start.bundle);
        let harness = HARNESS.replace("{busy}", if start.busy { "true" } else { "false" });
        let harness = format!("<script>{harness}\n{}</script>", start.before);
        let (path, html, head) = match &start.front {
            Front::Site(index) => ("/run/", index.replace("import(\"../", &format!("import(\"{site}/")), ""),
            Front::Dongle => ("/", DONGLE.replace(SITE, &site), DONGLE_HEAD),
        };
        let head = Box::leak(head.replace(SITE, &site).into_boxed_str());
        let shared = Arc::new(Shared {
            html: html.replacen("<title>", &format!("{harness}<title>"), 1),
            head,
            device: start.device,
            seen: Mutex::default(),
            told: Condvar::new(),
            from_device: AtomicU64::new(0),
            ask: Mutex::default(),
        });
        let listener = std::net::TcpListener::bind((start.ip, 0)).expect("a free port");
        let address = listener.local_addr().expect("a bound listener");
        listener.set_nonblocking(true).expect("a listener can wait for tokio");
        let (stop, stopped) = oneshot::channel();
        let serving = shared.clone();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
            runtime.block_on(async {
                let listener = TcpListener::from_std(listener).expect("a listener for tokio");
                tokio::select! {
                    () = serve(listener, serving) => {}
                    _ = stopped => {}
                }
            });
        });
        Self { address, path, shared, _stop: stop }
    }

    /// The page's address.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}{}", self.address, self.path)
    }

    /// Waits until `enough` of what was told; what was told by then, or at the end of `patience`, as an error.
    ///
    /// # Errors
    ///
    /// What was told, when it was never enough.
    pub fn wait(&self, patience: Secs<u32>, enough: impl Fn(&Seen) -> bool) -> Result<Seen, Seen> {
        let until = Instant::now() + Duration::from(patience);
        let mut seen = locked(&self.shared.seen);
        loop {
            if enough(&seen) {
                return Ok(seen.clone());
            }
            let Some(left) = until.checked_duration_since(Instant::now()) else {
                return Err(seen.clone());
            };
            seen = self.shared.told.wait_timeout(seen, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// How many messages the device behind the page sent so far.
    #[must_use]
    pub fn from_device(&self) -> u64 {
        self.shared.from_device.load(Ordering::Acquire)
    }

    /// Clicks the canvas at the point `x`, `y` of the page in CSS pixels, from its top left; a `y` below 0 counts from the bottom.
    /// `None` when the page is gone.
    pub fn click(&self, (x, y): (i32, i32)) -> Option<()> {
        self.ask(format!("click {x} {y}"))
    }

    /// Presses `keys` in the app, such as `Control+Shift+S`. `None` when the page is gone.
    pub fn key(&self, keys: &str) -> Option<()> {
        self.ask(format!("key {keys}"))
    }

    /// Has the page note whether it would ask before it closes: `leaving asks`, or `leaving is free`. `None` when the
    /// page is gone.
    pub fn leave(&self) -> Option<()> {
        self.ask("leave".to_owned())
    }

    fn ask(&self, what: String) -> Option<()> {
        locked(&self.shared.ask).as_ref()?.send(what).ok()
    }

    /// The canvas as PNG; `None` when the page does not draw any more.
    #[must_use]
    pub fn picture(&self) -> Option<Vec<u8>> {
        let before = locked(&self.shared.seen).pictures.len();
        self.ask("picture".to_owned())?;
        self.wait(PICTURE_PATIENCE, |seen| seen.pictures.len() > before).ok()?.pictures.pop()
    }
}

async fn serve(listener: TcpListener, shared: Arc<Shared>) {
    while let Ok((stream, _)) = listener.accept().await {
        let shared = shared.clone();
        tokio::spawn(async move {
            // A request that fails is one the browser took back.
            answer(stream, &shared).await.ok();
        });
    }
}

async fn answer(mut stream: TcpStream, shared: &Shared) -> io::Result<()> {
    let mut start = [0; 16];
    let got = stream.peek(&mut start).await?;
    let start = start.get(..got).unwrap_or_default();
    if start.starts_with(b"GET /ww ") {
        return device(stream, shared).await;
    }
    if start.starts_with(b"GET /report ") {
        return report(stream, shared).await;
    }
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") && head.len() < HEAD_MAX {
        head.push(stream.read_u8().await?);
    }
    let answer = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{}",
        shared.html.len(),
        shared.head,
        shared.html
    );
    stream.write_all(answer.as_bytes()).await?;
    stream.shutdown().await
}

/// Takes what the harness tells, and asks it for pictures.
async fn report(stream: TcpStream, shared: &Shared) -> io::Result<()> {
    let mut socket = tokio_tungstenite::accept_async(stream).await.map_err(io::Error::other)?;
    let (ask, mut asked) = mpsc::unbounded_channel();
    *locked(&shared.ask) = Some(ask);
    loop {
        tokio::select! {
            told = socket.next() => match told {
                Some(Ok(Message::Text(text))) => {
                    locked(&shared.seen).take(&text);
                    shared.told.notify_all();
                }
                Some(Ok(Message::Binary(picture))) => {
                    locked(&shared.seen).pictures.push(picture.to_vec());
                    shared.told.notify_all();
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return Ok(()),
            },
            Some(what) = asked.recv() => socket.send(Message::Text(what.into())).await.map_err(io::Error::other)?,
        }
    }
}

/// Carries the messages between the browser and the device: a kind byte, then the message.
async fn device(stream: TcpStream, shared: &Shared) -> io::Result<()> {
    let Some(mut host) = shared.device.as_deref().and_then(RawHost::connect) else {
        return Err(io::Error::other("no device behind this page"));
    };
    let mut socket = tokio_tungstenite::accept_async(stream).await.map_err(io::Error::other)?;
    loop {
        tokio::select! {
            from_page = socket.next() => match from_page {
                Some(Ok(Message::Binary(bytes))) => {
                    let Some((kind, message)) = bytes.split_first() else { continue };
                    host.send(*kind, message.to_vec()).map_err(|_unsent| io::Error::other("the device is gone"))?;
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return Ok(()),
            },
            from_device = host.recv() => {
                let Some((kind, message)) = from_device else { return Ok(()) };
                shared.from_device.fetch_add(1, Ordering::AcqRel);
                let mut bytes = vec![kind];
                bytes.extend(message);
                socket.send(Message::Binary(bytes.into())).await.map_err(io::Error::other)?;
            }
        }
    }
}
