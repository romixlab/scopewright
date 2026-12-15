//! The port to the WireWeaver hub: the devices it finds, opening and closing one, blinking one.

use core::fmt;
use std::sync::Arc;
pub use sw_api::sw_devices_api::DeviceRoute as Route;
use wire_weaver::call::BoxFuture;
use wire_weaver::slot::MountBackend;

/// Where a found device stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// Found, not opened.
    Present,
    /// Opened by this app.
    Open,
    /// Opened by another client of the hub, held by another program, or lent to one.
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
    /// The short name of the product its API declares: "pw"; its roles are named from it.
    pub short_name: Option<String>,
    /// The serial number.
    pub serial: String,
    /// The API it speaks, `crate@version`, once known.
    pub api: Option<String>,
    /// Where it stands.
    pub presence: Presence,
    /// Where it is plugged in: "usb 3-1.2".
    pub location: Option<String>,
    /// The firmware it runs, "portwright 0.5.0 (a1b2c3d)", once this app opened it and it told.
    pub firmware: Option<String>,
    /// How it is reached while open; `None` while nothing holds it.
    pub route: Option<Route>,
    /// The program that has a [Presence::Busy] device, where the hub names one.
    pub holder: Option<String>,
}

/// What the hub calls with its devices each time they change, and with `None` when it can no longer be reached.
pub type Follower = Arc<dyn Fn(Option<&[Found]>) + Send + Sync>;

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

    /// Calls `follower` with the devices now and after each change, and with `None` once the hub went away, until the
    /// port is dropped, from any thread.
    fn follow(&self, follower: Follower);

    /// Opens the device of `key`, through the hub when the hub has it; its API, to mount under its role.
    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>>;

    /// Closes the device of `key`; closing one not open does nothing.
    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>>;

    /// Blinks the device of `key` so a person finds it on the bench.
    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>>;
}
