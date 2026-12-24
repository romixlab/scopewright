//! A small file server for the folder: one address, `GET` and `HEAD`, open to every page as the public site is.

use crate::Error;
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
        if address.ip().is_unspecified() {
            return Err(Error::EveryNetwork);
        }
        let failed = |error| Error::Listen(address, error);
        let listener = Arc::new(TcpListener::bind(address).map_err(failed)?);
        let address = listener.local_addr().map_err(failed)?;
        let folder: Arc<Path> = folder.into();
        let worker = |_| {
            let (listener, folder) = (listener.clone(), folder.clone());
            std::thread::spawn(move || {
                // An accept or an answer that fails is one browser that left.
                while let Ok((stream, _)) = listener.accept() {
                    answer(stream, &folder).ok();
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

/// Answers the one request of `stream`.
fn answer(mut stream: TcpStream, folder: &Path) -> std::io::Result<()> {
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
        return send(&mut stream, "405 Method Not Allowed", "text/plain", b"GET and HEAD only\n", true);
    }
    let file = file_of(folder, target).and_then(|path| Some((content_type(&path), std::fs::read(path).ok()?)));
    match file {
        Some((kind, bytes)) => send(&mut stream, "200 OK", kind, &bytes, method == "GET"),
        None => send(&mut stream, "404 Not Found", "text/plain", b"no such file\n", method == "GET"),
    }
}

/// Every page may load the files, as on the public site: a device's start page comes from the device.
fn send(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8], with_body: bool) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\
         Cache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    if with_body {
        stream.write_all(body)?;
    }
    stream.flush()
}

/// The file `target` asks for; `None` for a path that could leave the folder.
fn file_of(folder: &Path, target: &str) -> Option<PathBuf> {
    let path = target.split(['?', '#']).next()?.strip_prefix('/')?;
    let plain = |part: &str| !part.starts_with('.') && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if path.is_empty() {
        return Some(folder.join("index.html"));
    }
    path.split('/').all(|part| !part.is_empty() && plain(part)).then(|| folder.join(path))
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(std::ffi::OsStr::to_str) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}
