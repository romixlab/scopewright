//! The port to the WireWeaver hub: the devices it finds, opening and closing one, blinking one.

use core::fmt;
use std::sync::Arc;
use wire_weaver::call::BoxFuture;
use wire_weaver::slot::MountBackend;

/// Where a found device stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// Found, not opened.
    Present,
    /// Opened by this app.
    Open,
    /// Opened by another client of the hub, or held by another program.
    Busy,
    /// Was found, now gone.
    Gone,
}

/// A device the hub finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The hub's stable key: `usb:<vid>:<pid>:<serial>[:<iface>]`.
    pub key: String,
    /// The product: "portwright".
    pub product: String,
    /// The serial number.
    pub serial: String,
    /// The API it speaks, `crate@version`, once known.
    pub api: Option<String>,
    /// Where it stands.
    pub presence: Presence,
    /// Where it is plugged in: "usb 3-1.2".
    pub location: Option<String>,
}

/// Why the hub could not answer.
#[derive(Debug)]
pub enum PortError {
    /// The WireWeaver hub is not running.
    NoHub,
    /// The hub knows no device of that key.
    UnknownDevice,
    /// The hub answered with an error.
    Hub(wire_weaver::call::Error),
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHub => f.write_str("the WireWeaver hub is not running"),
            Self::UnknownDevice => f.write_str("the hub knows no such device"),
            Self::Hub(e) => write!(f, "the hub: {e}"),
        }
    }
}

impl core::error::Error for PortError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Hub(e) => Some(e),
            Self::NoHub | Self::UnknownDevice => None,
        }
    }
}

/// The WireWeaver hub as the session reaches it.
pub trait HubPort: Send + Sync {
    /// The devices the hub finds, in the hub's order.
    fn devices(&self) -> BoxFuture<'_, Result<Vec<Found>, PortError>>;

    /// Opens the device of `key` through the hub; its API, to mount under its role.
    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>>;

    /// Closes the device of `key`; closing one not open does nothing.
    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>>;

    /// Blinks the device of `key` so a person finds it on the bench.
    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>>;
}
