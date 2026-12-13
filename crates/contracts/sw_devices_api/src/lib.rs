//! Hub commands: the devices found, roles bound to them, label, connect, identify.
//!
//! [HubApi] is the `hub` area of the command API root (`sw_api`). `sw_devices` does the work. Each connected
//! device's own API is mounted at the root under its role, `devices.pw0`, not here.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_api_types::{DeviceKey, LimitError, LookupError, PRODUCT_MAX, Role, RoleBinding};
#[cfg(feature = "std")]
use sw_api_types::{DeviceKeyOwned, RoleOwned};
use ww_api::prelude::*;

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

/// Commands on the devices the WireWeaver hub finds and the roles bound to them.
#[ww_trait(local = "Hub")]
pub trait HubApi {
    /// The devices the hub finds, at most [DEVICES_MAX].
    #[effect(read)]
    fn devices() -> Result<MaxLen<RefVec<'i, DeviceInfo<'i>>, DEVICES_MAX>, HubError>;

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

    /// Opens a role's device through the hub and mounts its API under `devices`.
    #[effect(edit)]
    fn connect(role: Role<'i>) -> Result<(), HubError>;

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

/// A device the hub finds.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DeviceInfo<'i> {
    /// The hub's stable key.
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
    /// The role name is not 1 to 32 ASCII letters, digits and '-'.
    BadRole,
    /// The hub knows no such device.
    UnknownDevice,
    /// No device is bound to the role.
    Unbound,
    /// The device is of another product than the role takes.
    WrongProduct,
    /// The WireWeaver hub is not running.
    NoHub,
}
ww_api::api_error!(HubError);

/// `Hub`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::HubApi, local_trait = "Hub");
}
#[cfg(feature = "local")]
pub use local::{Hub, HubDyn};
