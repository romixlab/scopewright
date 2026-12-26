//! What the host leaves in the app's own log (PLAT-15): who connected, who was turned away, how a session ended.

use core::net::{IpAddr, SocketAddr};
use logweaver_marks::Text;
use sw_client::Window;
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

/// `peer` joined as a program that calls the command API.
pub(crate) fn program_connected(peer: &Peer) {
    logweaver_marks::info!(name: "api.connect", "process {pid} connected to the command API", pid: u64 = pid(peer));
}

/// The program of `peer` left.
pub(crate) fn program_ended(peer: &Peer) {
    logweaver_marks::info!(name: "api.end", "process {pid} left the command API", pid: u64 = pid(peer));
}

/// `peer` was turned away: as many programs are connected as may be.
pub(crate) fn programs_full(peer: &Peer) {
    logweaver_marks::warn!(name: "api.full", "process {pid} turned away: too many programs", pid: u64 = pid(peer));
}

/// `peer` was not let in to the command API, for `why`.
pub(crate) fn program_refused(peer: &Peer, why: &'static str) {
    logweaver_marks::warn!(name: "api.refuse", "process {pid} not let in to the command API: {why}", pid: u64 = pid(peer), why: str = why);
}

/// Agents of other PCs may connect to `address`.
pub(crate) fn outside_open(address: SocketAddr) {
    let address = Text::format(format_args!("{address}"));
    logweaver_marks::info!(name: "mcp.outside.open", "agents of other PCs connect to {address}", address: str = address.as_str());
}

/// No agent of another PC may connect any more.
pub(crate) fn outside_closed() {
    logweaver_marks::info!(name: "mcp.outside.close", "agents of other PCs cannot connect any more");
}

/// The agent of a tile connected from `pc`.
pub(crate) fn outside_joined(pc: IpAddr) {
    let pc = Text::format(format_args!("{pc}"));
    logweaver_marks::info!(name: "mcp.outside.connect", "a tile's agent connected from {pc}", pc: str = pc.as_str());
}

/// The connection from `pc` ended.
pub(crate) fn outside_ended(pc: IpAddr) {
    let pc = Text::format(format_args!("{pc}"));
    logweaver_marks::info!(name: "mcp.outside.end", "a tile's agent disconnected from {pc}", pc: str = pc.as_str());
}

/// `pc` got no session, for `why`.
pub(crate) fn outside_refused(pc: IpAddr, why: &'static str) {
    let pc = Text::format(format_args!("{pc}"));
    logweaver_marks::warn!(name: "mcp.outside.refuse", "{pc} got no session: {why}", pc: str = pc.as_str(), why: str = why);
}

/// The socket gave no connection.
pub(crate) fn not_accepted(error: &std::io::Error) {
    let error = Text::format(format_args!("{error}"));
    logweaver_marks::warn!(name: "mcp.accept", "a connection was not taken: {error}", error: str = error.as_str());
}
