//! The port to the devices: those the WireWeaver hub finds and those this PC reaches directly, opening and closing
//! one, blinking one.

use crate::demo::{DemoDevice, DemoPlug};
use crate::sound::SoundInput;
use core::fmt;
use eventfull_audio_in::EndpointOwned;
use std::sync::Arc;
pub use sw_api::sw_devices_api::{DeviceRoute as Route, FirmwareMismatch};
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

/// A device the hub finds, or this PC reaches directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The stable key the hub knows it by: `usb:<vid>:<pid>:<serial>[:<iface>]`, `lan:<instance>`.
    pub key: String,
    /// The product: "portwright".
    pub product: String,
    /// The short name of the product its API declares: "pw"; its roles are named from it.
    pub short_name: Option<String>,
    /// The number and revision of its board, "b135b": from the listing, or once this app opened it and it told. The
    /// roles of a device whose API declares no short name are named from it.
    pub board: Option<String>,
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

/// Where the port looks for devices. A source that is off is still listed through a running hub.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sources {
    /// The WireWeaver hub runs and its devices are listed.
    pub hub: bool,
    /// The USB devices of this PC are listed directly.
    pub usb: bool,
    /// The servers on the LAN are listed directly.
    pub lan: bool,
    /// The devices served in this process are listed directly.
    pub in_process: bool,
    /// The debug probes of this PC are listed directly.
    pub rtt: bool,
    /// The servers on the LAN are listed once [HubPort::discover] is called; it has not been, or the search failed to
    /// start.
    pub discover: bool,
    /// Whether the sound cards of this PC are listed.
    pub sound: Sound,
    /// Whether the serial ports of this PC are listed.
    pub serial: Serial,
}

/// Whether the port lists the serial ports of this PC (UART-4).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Serial {
    /// The port looks for no serial port, or did not yet.
    #[default]
    Unsearched,
    /// They are listed.
    Listed,
    /// They are not listed: the system's refusal in words, at most `REASON_MAX` bytes.
    Off(String),
}

/// Whether the port lists the sound cards of this PC (DEV-19).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Sound {
    /// The port has no sound backend: it lists no sound card.
    #[default]
    Unsearched,
    /// They are listed through the backend of this name, at most `BACKEND_MAX` bytes: "wasapi exclusive"; `remote`
    /// says whether this session runs through a Windows Remote Desktop session, so the cards listed are Remote
    /// Audio, not this PC's own (AUD-12).
    Listed {
        /// The backend and its mode.
        backend: String,
        /// Whether this session runs through a Remote Desktop session.
        remote: bool,
    },
    /// They are not listed: the backend's refusal in words, at most `REASON_MAX` bytes, such as why no backend serves
    /// this PC.
    Off(String),
    /// A setting of the system keeps the sound inputs from programs (REC-7).
    Denied,
}

/// The devices the port lists, and where it looked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    /// The devices, sorted by key.
    pub found: Vec<Found>,
    /// Where they were looked for.
    pub sources: Sources,
}

/// What the port calls with its listing each time it changes, and with `None` when the devices can no longer be read.
pub type Follower = Arc<dyn Fn(Option<&Listing>) + Send + Sync>;

/// Why the port could not answer.
#[derive(Debug)]
pub enum PortError {
    /// The hub knows no device of that key.
    UnknownDevice,
    /// The device is not open, and only an open one moves.
    NotOpen,
    /// The device did not move, for `reason` as wire_weaver words it.
    Move {
        /// Why, in kind.
        refusal: MoveRefusal,
        /// Why, in words: for [MoveRefusal::InUse] the programs that use the device.
        reason: String,
    },
    /// The device's firmware and this app speak different versions: one of them has to be updated (DEV-36).
    Mismatch(FirmwareMismatch),
    /// The hub answered with an error.
    Hub(wire_weaver::call::Error),
    /// The port does not search the local network.
    NoLan,
    /// The search of the local network did not start.
    LanStart(wire_weaver::call::Source),
}

/// Why a device did not move between this app and the hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveRefusal {
    /// Other programs use it through the hub: it stays there.
    InUse,
    /// No hub runs, and none could start.
    NoHub,
    /// The hub did not take it or did not give it: it stays where it is.
    Stayed,
    /// The connection went while moving.
    Lost,
}

/// Why a level of a device is not armed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArmRefused {
    /// The device guards no outputs there, and why: its firmware lets no program arm them, a person set the level to go on
    /// without a host, or the port arms nothing.
    Unguarded(String),
    /// The device or another program refused it.
    Refused(String),
}

/// The refusal of a move to a route this app does not know.
#[must_use]
pub(crate) fn unknown_route() -> PortError {
    PortError::Move {
        refusal: MoveRefusal::Stayed,
        reason: "the route is one this app does not know".to_owned(),
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownDevice => f.write_str("the hub knows no such device"),
            Self::NotOpen => f.write_str("the device is not open"),
            Self::Move { refusal, reason } => {
                let what = match refusal {
                    MoveRefusal::InUse => "other programs use the device through the hub",
                    MoveRefusal::NoHub => "no WireWeaver hub runs, and none could start",
                    MoveRefusal::Stayed => "the device stays where it is",
                    MoveRefusal::Lost => "the connection went while moving",
                };
                write!(f, "{what}: {reason}")
            }
            Self::Mismatch(mismatch) => write!(f, "{mismatch}"),
            Self::Hub(e) => write!(f, "the hub: {e}"),
            Self::NoLan => f.write_str("this session does not search the local network"),
            Self::LanStart(e) => write!(f, "the search of the local network did not start: {e}"),
        }
    }
}

impl core::error::Error for PortError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Hub(e) => Some(e),
            Self::LanStart(e) => Some(e.as_ref()),
            Self::UnknownDevice | Self::NotOpen | Self::Move { .. } | Self::Mismatch(_) | Self::NoLan => None,
        }
    }
}

/// Why a port that arms nothing arms no level.
#[cfg(not(target_arch = "wasm32"))]
const ARMS_NOTHING: &str = "it is reached in a way that arms nothing";

/// The devices as the session reaches them: through the WireWeaver hub when it runs, and directly.
pub trait HubPort: Send + Sync {
    /// The devices found now, sorted by key, and where they were looked for.
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>>;

    /// Calls `follower` with the listing now and after each change, and with `None` while the devices cannot be read,
    /// until the port is dropped, from any thread.
    fn follow(&self, follower: Follower);

    /// Opens the device of `key`, through the hub when the hub has it; its API, to mount under its role.
    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>>;

    /// Closes the device of `key`; closing one not open does nothing.
    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>>;

    /// Blinks the device of `key` so a person finds it on the bench.
    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>>;

    /// Moves the open device of `key` to `to`, keeping its connection and streams. A move into the hub starts the
    /// hub when none runs; nothing else does. A route this app does not know leaves the device where it is.
    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>>;

    /// Arms the level at `level`, ids from the root of its API, of the open device of `key`: once the pings stop, the
    /// device sets the outputs there to the values its API declares (SCR-10).
    #[cfg(not(target_arch = "wasm32"))]
    fn arm(&self, _key: &str, _level: &[u32]) -> BoxFuture<'static, Result<crate::ww_hub::ArmedLevel, ArmRefused>> {
        Box::pin(core::future::ready(Err(ArmRefused::Unguarded(ARMS_NOTHING.to_owned()))))
    }

    /// What the open device of `key` sets the property at `property` to by itself, ids from the root of its API, as that
    /// API declares it. Asks the device nothing.
    ///
    /// # Errors
    ///
    /// Why it sets nothing there: no program can arm a level above it.
    #[cfg(not(target_arch = "wasm32"))]
    fn own_values(&self, _key: &str, _property: &[u32]) -> Result<crate::ww_hub::OwnValues, String> {
        Err(ARMS_NOTHING.to_owned())
    }

    /// The mount slot at `path`, ids from the root of its API, of the open device of `key`: it follows what is loaded there,
    /// until it is dropped (DEV-40).
    fn slot(&self, _key: &str, _path: &[u32]) -> BoxFuture<'static, Result<Arc<dyn MountBackend>, PortError>> {
        Box::pin(core::future::ready(Err(PortError::Hub(wire_weaver::call::Error::unimplemented(
            "this port reaches no slots of a device",
        )))))
    }

    /// Starts the search of the local network where [Sources::discover] says it waits; does nothing while it runs.
    /// The listing then holds the servers found there, and the followers hear of it.
    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>>;

    /// The sound card's capture endpoint of `key`, while it is open; `None` for every other device (DEV-19).
    fn sound(&self, _key: &str) -> Option<Arc<dyn SoundInput>> {
        None
    }

    /// The sound cards' capture endpoints as the system lists them, open or not; none from a port without sound cards.
    fn sound_endpoints(&self) -> Vec<EndpointOwned> {
        Vec::new()
    }

    /// Plugs in the pretend device of the demo (PLAT-10) until the answer is dropped: a second caller shares the
    /// running one. `None` from a port that has none. Only the person's click on the demo calls this.
    fn plug_demo(&self) -> BoxFuture<'_, Result<Option<DemoPlug>, wire_weaver::call::Error>> {
        Box::pin(core::future::ready(Ok(None)))
    }

    /// Starts a pretend device of its own, which no list shows: a script is tried on it (SCR-1). `None` from a port
    /// that has none.
    fn demo_apart(&self) -> BoxFuture<'_, Result<Option<Arc<dyn DemoDevice>>, wire_weaver::call::Error>> {
        Box::pin(core::future::ready(Ok(None)))
    }
}
