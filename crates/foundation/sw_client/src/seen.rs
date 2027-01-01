//! Which windows run, each with the process it belongs to: for a program that lets a person choose one (AI-49).

use crate::Window;
use crate::hello::{Answer, Hello, HelloError};
use futures_util::future::join_all;
use futures_util::io::AsyncWriteExt as _;
use std::path::Path;
use sw_api::SCOPEWRIGHT_API_WIRE_VERSION;
use tokio::time::timeout;
use ww_si::Millis;

/// How long a window may take to answer before it is taken as it is.
const ANSWER_WAIT_MAX: Millis<u32> = Millis::new(2_000);

/// A window that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// Its number.
    pub window: Window,
    /// The id of its process, where the system tells it: Linux and Windows do, macOS does not.
    pub pid: Option<u32>,
}

/// The windows that listen in `dir`, the lowest number first. Each is told `name` and no more: a program that only looks is
/// never an actor. It runs on a tokio runtime with I/O and time.
///
/// A window that refuses the program or speaks another version runs all the same. One that does not let it in is left out.
///
/// # Errors
///
/// When `name` cannot be a program's.
pub async fn seen(dir: &Path, name: &str) -> Result<Vec<Seen>, HelloError> {
    let hello = Hello {
        wire: SCOPEWRIGHT_API_WIRE_VERSION,
        name: name.to_owned(),
        version: String::new(),
        tile: None,
        project: None,
    };
    let text = hello.to_text()?;
    let looks = join_all(Window::all().map(|window| look(window, dir, &text)));
    Ok(looks.await.into_iter().flatten().collect())
}

/// Looks for `window` in `dir` with the hello `text`; `None` when nobody listens there.
async fn look(window: Window, dir: &Path, text: &str) -> Option<Seen> {
    let (mut stream, peer) = ww_local_socket::connect(&window.api_socket(dir)).await.ok()?;
    let polite = async {
        stream.write_all(text.as_bytes()).await?;
        stream.flush().await?;
        Answer::read(&mut stream).await
    };
    // whatever it answers, it runs: the hello only keeps it from taking the look for a program that broke off
    let _answer = timeout(ANSWER_WAIT_MAX.into(), polite).await;
    Some(Seen { window, pid: peer.pid })
}
