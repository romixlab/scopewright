//! What the host leaves in the app's own log (PLAT-15): who connected, who was turned away, how a session ended.

use crate::window::Window;
use logweaver_marks::Text;
use sw_mcp::ServeError;
use ww_local_socket::Peer;

/// The process id of `peer`, 0 where the system does not tell it.
fn pid(peer: &Peer) -> u64 {
    peer.pid.unwrap_or_default().into()
}

/// The host of `window` listens.
pub(crate) fn listening(window: Window) {
    let window = Text::format(format_args!("{window}"));
    logweaver_marks::info!(name: "mcp.listen", "agents connect to window {window}", window: str = window.as_str());
}

/// `peer` connected.
pub(crate) fn connected(peer: &Peer) {
    logweaver_marks::info!(name: "mcp.connect", "process {pid} connected", pid: u64 = pid(peer));
}

/// `peer` was turned away: as many sessions are open as may be.
pub(crate) fn full(peer: &Peer) {
    logweaver_marks::warn!(name: "mcp.full", "process {pid} turned away: too many sessions", pid: u64 = pid(peer));
}

/// `peer` got no session, for `why`.
pub(crate) fn refused(peer: &Peer, why: &'static str) {
    logweaver_marks::warn!(name: "mcp.refuse", "process {pid} got no session: {why}", pid: u64 = pid(peer), why: str = why);
}

/// The session of `peer` ended. A client that did not open one is named without its message, which is not logged.
pub(crate) fn ended(peer: &Peer, how: &Result<(), ServeError>) {
    let why = match how {
        Ok(()) => {
            logweaver_marks::info!(name: "mcp.end", "process {pid} disconnected", pid: u64 = pid(peer));
            return;
        }
        Err(ServeError::Silent) => "it did not open one in time",
        Err(ServeError::Initialize(_)) => "its first message opened none",
        Err(ServeError::Session(_)) => "its task failed",
    };
    logweaver_marks::warn!(name: "mcp.fail", "no session for process {pid}: {why}", pid: u64 = pid(peer), why: str = why);
}

/// The socket gave no connection.
pub(crate) fn not_accepted(error: &std::io::Error) {
    let error = Text::format(format_args!("{error}"));
    logweaver_marks::warn!(name: "mcp.accept", "a connection was not taken: {error}", error: str = error.as_str());
}
