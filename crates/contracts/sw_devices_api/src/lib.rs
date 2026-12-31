//! Hub commands: the devices found and where they were looked for, roles bound to them, label, connect, move,
//! identify.
//!
//! [HubApi] is the `hub` area of the command API root (`sw_api`). `sw_devices` does the work. Each connected
//! device's own API is mounted at the root under its role, `devices.pw0`, not here.
#![cfg_attr(not(feature = "std"), no_std)]

mod mismatch;

pub use mismatch::{FirmwareMismatch, OlderSide, SpokenLayer, SpokenVersion};
use sw_api_types::{DeviceKey, LimitError, LookupError, PRODUCT_MAX, Role, RoleBinding};
#[cfg(feature = "std")]
use sw_api_types::{DeviceKeyOwned, RoleOwned};
use ww_api::prelude::*;

/// What the key of a sound card's endpoint starts with: an endpoint of the session's own PC, served in its process.
pub const SOUND_KEY_PREFIX: &str = "sound:";
/// What the key of a serial port starts with: a port of the session's own PC, served in its process.
pub const SERIAL_KEY_PREFIX: &str = "serial:";
/// Most devices the hub lists.
pub const DEVICES_MAX: usize = 64;
/// Most roles of a session.
pub const ROLES_MAX: usize = 32;
/// Longest serial number, in bytes.
pub const SERIAL_MAX: usize = 64;
/// Longest API name and version, in bytes: "portwright_api@0.8.0".
pub const API_NAME_MAX: usize = 64;
/// Longest location text, in bytes: "usb 3-1.2".
pub const LOCATION_MAX: usize = 64;
/// Longest device label, in bytes.
pub const LABEL_MAX: usize = 64;
/// Longest firmware line, in bytes: "portwright 0.5.0 (a1b2c3d-dirty)".
pub const FIRMWARE_MAX: usize = 96;
/// Longest name of a program that holds a device, in bytes.
pub const HOLDER_MAX: usize = 64;
/// Longest name of a sound capture backend, in bytes: "wasapi exclusive".
pub const BACKEND_MAX: usize = 32;
/// Longest reason, in bytes: why a move was refused, naming the programs that use the device, or why the sound cards
/// are not listed.
pub const REASON_MAX: usize = 192;

/// Commands on the devices found, through the WireWeaver hub and directly, and the roles bound to them.
#[ww_trait(local = "Hub")]
pub trait HubApi {
    /// The devices found, at most [DEVICES_MAX].
    #[effect(read)]
    fn devices() -> Result<MaxLen<RefVec<'i, DeviceInfo<'i>>, DEVICES_MAX>, HubError>;

    /// Where the devices are looked for.
    #[effect(read)]
    fn sources() -> Result<DeviceSources<'i>, HubError>;

    /// Starts the search of the local network for devices, for the rest of the session. A session whose sources say
    /// `discover` opens no network socket before it. Does nothing while the search runs.
    #[effect(outbound)]
    fn discover() -> Result<(), HubError>;

    /// The session's roles and the devices bound to them, at most [ROLES_MAX].
    #[effect(read)]
    fn roles() -> Result<MaxLen<RefVec<'i, RoleBinding<'i>>, ROLES_MAX>, HubError>;

    /// Binds a role to a device, adding the role when it is new.
    #[effect(edit)]
    fn bind(role: Role<'i>, device: DeviceKey<'i>) -> Result<(), HubError>;

    /// Pins a role to its device's serial, or lets it take any device of its product.
    #[effect(edit)]
    fn pin(role: Role<'i>, pinned: bool) -> Result<(), HubError>;

    /// Sets the project's label of a device; `None` removes it.
    #[effect(edit)]
    fn label(device: DeviceKey<'i>, text: Option<MaxLen<&'i str, LABEL_MAX>>) -> Result<(), HubError>;

    /// Opens a role's device, directly or through the hub when the hub has it, and mounts its API under `devices`.
    #[effect(edit)]
    fn connect(role: Role<'i>) -> Result<(), HubError>;

    /// Moves a role's open device to the route `to`, keeping its streams: into the hub, so other programs share it,
    /// or out of it into this app alone. A move into the hub starts the hub when none runs.
    #[effect(edit)]
    fn move_to(role: Role<'i>, to: DeviceRoute) -> Result<(), MoveError<'i>>;

    /// Closes a role's device and empties its mount.
    #[effect(edit)]
    fn disconnect(role: Role<'i>) -> Result<(), HubError>;

    /// Takes a role out of the session; its device, if any, keeps no role until it arrives again.
    #[effect(edit)]
    fn remove(role: Role<'i>) -> Result<(), HubError>;

    /// Blinks a role's device so a person can find it on the bench.
    #[effect(actuate)]
    fn identify(role: Role<'i>) -> Result<(), HubError>;
}

/// Where a device stands.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum DeviceState {
    /// Found, not opened.
    Present,
    /// Opened by this app.
    Open,
    /// Opened by another client of the hub.
    Busy,
    /// Was found, now gone.
    Gone,
}

/// How an open device is reached.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum DeviceRoute {
    /// The program that opened it holds it itself.
    Direct,
    /// The hub holds it, for every program that asks.
    Hub,
}

/// Where the devices are looked for; a source that is off is still listed through a running hub.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DeviceSources<'i> {
    /// The WireWeaver hub runs, and its devices are listed.
    pub hub: bool,
    /// The USB devices of this PC are listed directly.
    pub usb: bool,
    /// The servers on the LAN are listed directly.
    pub lan: bool,
    /// The devices served in the session's process are listed directly.
    pub in_process: bool,
    /// The debug probes of this PC are listed directly.
    pub rtt: bool,
    /// The servers on the LAN are listed once `discover` is called; it has not been, or the search failed to start.
    pub discover: bool,
    /// Whether the sound cards of the session's PC are listed, and why not.
    pub sound: SoundCards<'i>,
    /// Whether the serial ports of the session's PC are listed, and why not.
    pub serial: SerialPorts<'i>,
}

/// Whether the serial ports of the session's PC are listed beside the devices.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum SerialPorts<'i> {
    /// The session looks for no serial port: a browser page reaches none.
    Unsearched,
    /// The serial ports are listed.
    Listed,
    /// The serial ports are not listed: the system refused.
    Off {
        /// Why, as the system says it.
        why: MaxLen<&'i str, REASON_MAX>,
    },
}

/// Whether the sound cards of the session's PC are listed beside the devices.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum SoundCards<'i> {
    /// The session lists no sound card of its own: it was opened without a port to them.
    Unsearched,
    /// The sound cards are listed through a capture backend.
    Listed {
        /// The backend and its mode: "wasapi exclusive".
        backend: MaxLen<&'i str, BACKEND_MAX>,
        /// Whether this session runs on a Windows Remote Desktop session: the cards listed are Remote Audio, not
        /// this PC's own (AUD-12).
        remote: bool,
    },
    /// The sound cards are not listed: no backend serves this PC, or its backend refused.
    Off {
        /// Why, as the backend says it.
        why: MaxLen<&'i str, REASON_MAX>,
    },
    /// A setting of the system keeps the sound inputs from programs (REC-7).
    Denied,
}

/// A device found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DeviceInfo<'i> {
    /// The stable key the hub knows it by.
    pub key: DeviceKey<'i>,
    /// The product: "portwright".
    pub product: MaxLen<&'i str, PRODUCT_MAX>,
    /// The serial number.
    pub serial: MaxLen<&'i str, SERIAL_MAX>,
    /// The API it speaks.
    pub api: MaxLen<&'i str, API_NAME_MAX>,
    /// Where it stands.
    pub state: DeviceState,
    /// Where it is plugged in.
    pub location: MaxLen<&'i str, LOCATION_MAX>,
    /// The project's label of it.
    pub label: Option<MaxLen<&'i str, LABEL_MAX>>,
    /// The role bound to it.
    pub role: Option<Role<'i>>,
    /// The firmware it runs, known once this app opened it.
    pub firmware: Option<MaxLen<&'i str, FIRMWARE_MAX>>,
    /// How it is reached; `None` while nothing holds it.
    pub route: Option<DeviceRoute>,
    /// The program that has a [DeviceState::Busy] device, where the hub names one.
    pub holder: Option<MaxLen<&'i str, HOLDER_MAX>>,
    /// Why this app cannot talk to its firmware, found as it was last connected; `None` once it was opened.
    pub mismatch: Option<FirmwareMismatch>,
}

/// Why a hub command failed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum HubError {
    /// {lookup}
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// The role name is not 1 to 32 ASCII letters, digits, '-' and '_'.
    BadRole,
    /// The hub knows no such device.
    UnknownDevice,
    /// No device is bound to the role.
    Unbound,
    /// The device is of another product than the role takes.
    WrongProduct,
    /// The session reaches no devices.
    NoHub,
    /// This session does not search the local network.
    NoLan,
    /// {mismatch}
    Mismatch {
        /// What the device's firmware and this app speak differently.
        mismatch: FirmwareMismatch,
    },
}
ww_api::api_error!(HubError);

/// Why a move of a device failed. The device stays where it was, except after [MoveError::Lost].
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum MoveError<'i> {
    /// Why the device could not be found.
    Hub {
        /// Why the device could not be found.
        error: HubError,
    },
    /// The device is not open: connect it first.
    NotOpen,
    /// The route is one this session does not know.
    UnknownRoute,
    /// Other programs use the device through the hub.
    InUse {
        /// The programs, as the hub names them.
        programs: MaxLen<&'i str, REASON_MAX>,
    },
    /// No WireWeaver hub runs, and none could start.
    NoHub {
        /// Why none could start.
        why: MaxLen<&'i str, REASON_MAX>,
    },
    /// The hub did not take the device or did not give it: it stays where it is.
    Stayed {
        /// Why the hub did not take it or give it.
        why: MaxLen<&'i str, REASON_MAX>,
    },
    /// The connection went while moving.
    Lost {
        /// What ended it.
        why: MaxLen<&'i str, REASON_MAX>,
    },
}
ww_api::api_error!(MoveError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(MoveErrorOwned);

// By hand until shrink_wrap's MaxLen has Display (P2401#15dec-1455b); then the derive's `display` writes it.
#[cfg(feature = "std")]
impl core::fmt::Display for MoveErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Hub { error } => write!(f, "{error}"),
            Self::NotOpen => f.write_str("the device is not open: connect it first"),
            Self::UnknownRoute => f.write_str("the route is one this session does not know"),
            Self::InUse { programs } => write!(f, "other programs use the device through the hub: {}", **programs),
            Self::NoHub { why } => write!(f, "no WireWeaver hub runs, and none could start: {}", **why),
            Self::Stayed { why } => write!(f, "the device stays where it is: {}", **why),
            Self::Lost { why } => write!(f, "the connection went while moving: {}", **why),
            Self::Unknown(_) => f.write_str("the move failed in a way this program does not know"),
        }
    }
}

/// `Hub`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::HubApi, local_trait = "Hub");
}
#[cfg(feature = "local")]
pub use local::{Hub, HubDyn};
