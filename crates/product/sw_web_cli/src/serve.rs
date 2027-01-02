//! A small file server for the folder: one address, `GET` and `HEAD`, open to every page as the public site is.
//!
//! It answers as the site does: a folder's address ends with `/` and shows its `index.html`. The root without a page of
//! its own leads to the app's start page, and so does a root that names a device: released Portwright firmware sends
//! the browser there.

use crate::{Error, START_PAGE};
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use ww_si::{Bytes, Secs};

/// The connections answered at once at most; more wait for the system to hand them over.
pub const WORKERS: usize = 8;

/// The bytes of a request's head at most.
const HEAD_MAX: Bytes<u64> = Bytes::new(16 * 1024);

/// How long a browser may take for a part of its request or of the answer.
const PATIENCE: Secs<u32> = Secs::new(10);

/// Serves a folder on one address until the process ends.
#[derive(Debug)]
pub struct Server {
    address: SocketAddr,
    workers: Vec<JoinHandle<()>>,
}

impl Server {
    /// Serves `folder` on `address`, on that one alone. Port 0 takes a free one.
    ///
    /// # Errors
    ///
    /// [Error::EveryNetwork] for an address that means every network, [Error::Listen] for one that is not free.
    pub fn start(address: SocketAddr, folder: &Path) -> Result<Self, Error> {
        Self::over(address, &[folder])
    }

    /// Serves `folders` on `address` as one: a file comes from the first that has it.
    ///
    /// # Errors
    ///
    /// As [`Self::start`].
    pub fn over(address: SocketAddr, folders: &[&Path]) -> Result<Self, Error> {
        if address.ip().is_unspecified() {
            return Err(Error::EveryNetwork);
        }
        let failed = |error| Error::Listen(address, error);
        let listener = Arc::new(TcpListener::bind(address).map_err(failed)?);
        let address = listener.local_addr().map_err(failed)?;
        let folders: Arc<[PathBuf]> = folders.iter().map(|folder| folder.to_path_buf()).collect();
        let worker = |_| {
            let (listener, folders) = (listener.clone(), folders.clone());
            std::thread::spawn(move || {
                // An accept or an answer that fails is one browser that left.
                while let Ok((stream, _)) = listener.accept() {
                    answer(stream, &folders).ok();
                }
            })
        };
        Ok(Self { address, workers: (0..WORKERS).map(worker).collect() })
    }

    /// The address it listens on.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Serves until the process ends.
    pub fn wait(self) {
        for worker in self.workers {
            // A worker that panicked leaves the others serving.
            worker.join().ok();
        }
    }
}

/// What a request comes to.
struct Reply {
    status: &'static str,
    kind: &'static str,
    /// Where the browser is sent instead.
    location: Option<String>,
    body: Vec<u8>,
}

impl Reply {
    fn text(status: &'static str, body: &str) -> Self {
        Self {
            status,
            kind: "text/plain",
            location: None,
            body: body.as_bytes().to_vec(),
        }
    }

    /// The reply to a `GET` of `target`.
    fn to(folders: &[PathBuf], target: &str) -> Self {
        match found(folders, target) {
            Some(Found::File(path)) => match std::fs::read(&path) {
                Ok(body) => Self {
                    status: "200 OK",
                    kind: content_type(&path),
                    location: None,
                    body,
                },
                Err(_) => Self::missing(folders),
            },
            Some(Found::Elsewhere(address)) => Self { location: Some(address), ..Self::text("302 Found", "") },
            None => Self::missing(folders),
        }
    }

    /// The site's own page for an address without one, where a folder has it.
    fn missing(folders: &[PathBuf]) -> Self {
        let page = folders.iter().find_map(|folder| std::fs::read(folder.join("404.html")).ok());
        let status = "404 Not Found";
        match page {
            Some(body) => Self { status, kind: HTML, location: None, body },
            None => Self::text(status, "no such file\n"),
        }
    }
}

/// Answers the one request of `stream`.
fn answer(mut stream: TcpStream, folders: &[PathBuf]) -> std::io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE.into()))?;
    stream.set_write_timeout(Some(PATIENCE.into()))?;
    let mut reader = BufReader::new((&stream).take(HEAD_MAX.get()));
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut line = String::new();
    // The head ends with an empty line; a browser that still writes when the socket closes reports a reset.
    while reader.read_line(&mut line)? > "\r\n".len() {
        line.clear();
    }
    let mut words = request.split_ascii_whitespace();
    let (method, target) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    if !matches!(method, "GET" | "HEAD") {
        return send(&mut stream, &Reply::text("405 Method Not Allowed", "GET and HEAD only\n"), true);
    }
    send(&mut stream, &Reply::to(folders, target), method == "GET")
}

/// Every page may load the files, as on the public site: a device's start page comes from the device.
fn send(stream: &mut TcpStream, reply: &Reply, with_body: bool) -> std::io::Result<()> {
    let location = reply.location.as_ref().map(|address| format!("Location: {address}\r\n")).unwrap_or_default();
    write!(
        stream,
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{location}Access-Control-Allow-Origin: *\r\n\
         Cache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        reply.status,
        reply.kind,
        reply.body.len()
    )?;
    if with_body {
        stream.write_all(&reply.body)?;
    }
    stream.flush()
}

/// What an address leads to.
enum Found {
    File(PathBuf),
    /// Another address of this server.
    Elsewhere(String),
}

/// What `target` asks for; `None` for nothing there, and for a path that could leave the folders.
fn found(folders: &[PathBuf], target: &str) -> Option<Found> {
    let target = target.split('#').next()?;
    let (address, query) = target.split_at(target.find('?').unwrap_or(target.len()));
    let path = address.strip_prefix('/')?;
    let plain = |part: &str| !part.starts_with('.') && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    let inside = path.strip_suffix('/').unwrap_or(path);
    if !path.is_empty() && !inside.split('/').all(|part| !part.is_empty() && plain(part)) {
        return None;
    }
    let file = |path: &str| folders.iter().map(|folder| folder.join(path)).find(|file| file.is_file());
    if path.is_empty() {
        let page = file("index.html").filter(|_| !names_a_device(query));
        let start = || file(START_PAGE).map(|_| Found::Elsewhere(format!("/run/{query}")));
        return page.map(Found::File).or_else(start);
    }
    if path.ends_with('/') {
        return file(&format!("{path}index.html")).map(Found::File);
    }
    let folder = || file(&format!("{path}/index.html")).map(|_| Found::Elsewhere(format!("/{path}/{query}")));
    file(path).map(Found::File).or_else(folder)
}

/// Whether `query`, with its `?`, has the key that the start page of a Portwright puts the device's address in.
fn names_a_device(query: &str) -> bool {
    query.trim_start_matches('?').split('&').any(|pair| pair.starts_with("device="))
}

const HTML: &str = "text/html; charset=utf-8";

/// The type of a file by its name's ending.
const TYPES: [(&str, &str); 14] = [
    ("html", HTML),
    ("js", "text/javascript"),
    ("wasm", "application/wasm"),
    ("json", "application/json"),
    ("css", "text/css; charset=utf-8"),
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("webm", "video/webm"),
    ("mp4", "video/mp4"),
    ("woff2", "font/woff2"),
    ("xml", "application/xml"),
    ("txt", "text/plain; charset=utf-8"),
];

fn content_type(path: &Path) -> &'static str {
    let ending = path.extension().and_then(std::ffi::OsStr::to_str);
    let known = TYPES.iter().find(|(name, _)| Some(*name) == ending);
    known.map_or("application/octet-stream", |(_, kind)| kind)
}
