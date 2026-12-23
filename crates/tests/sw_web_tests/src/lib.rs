#![doc = include_str!("../README.md")]

mod browser;
mod page;
mod seen;

pub use browser::{Backend, Browser, Kind};
pub use page::{Front, Page, Start};
pub use seen::{Frame, Seen};

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::PathBuf;

/// The folder `just web` makes; `None` before it ran.
#[must_use]
pub fn bundle() -> Option<PathBuf> {
    let folder = target().join("web");
    folder.join(sw_web_cli::MANIFEST).exists().then_some(folder)
}

/// Where the pictures of the tests go, to look at after a failure.
#[must_use]
pub fn pictures() -> PathBuf {
    target().join("web-tests")
}

fn target() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../target"))
}

/// An address of this PC on its network, where a browser grants a page none of what it grants to localhost; `None`
/// without a network.
#[must_use]
pub fn network_address() -> Option<IpAddr> {
    // Connecting a UDP socket sends nothing: it asks the system which of its addresses it would send from.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    let anywhere: SocketAddr = "192.0.2.1:9".parse().ok()?;
    socket.connect(anywhere).ok()?;
    Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_loopback())
}
