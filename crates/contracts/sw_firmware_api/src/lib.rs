//! Firmware commands: the latest release for the devices, what each of them records or drives, and their update one
//! after another (DEV-4).
//!
//! [FirmwareApi] is the `firmware` area of the command API root (`sw_api`). An update belongs to the session, not to
//! the panel that asked for it: it goes on when the panel closes, and [FirmwareApi::status] shows how far it is. The
//! app does the work with an updater of its own; a session without one, such as the web build, says why.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_api_types::Role;
#[cfg(feature = "std")]
use sw_api_types::RoleOwned;
use ww_api::prelude::*;
use ww_si::{Bytes, Secs};

/// Most devices of one update.
pub const UPDATE_DEVICES_MAX: usize = 64;
/// Longest version, in bytes: "0.41.0-rc.1".
pub const VERSION_MAX: usize = 64;
/// Longest serial number, in bytes.
pub const SERIAL_MAX: usize = 64;
/// Longest day of a release, in bytes: "9 Dec 2026".
pub const PUBLISHED_MAX: usize = 32;
/// Most notes of a release.
pub const NOTES_MAX: usize = 8;
/// Longest note of a release, in bytes.
pub const NOTE_MAX: usize = 200;
/// Longest reason or advice, in bytes.
pub const TEXT_MAX: usize = 512;
/// Most things told that a device drives.
pub const DRIVES_MAX: usize = 8;
/// Longest name of what a device drives, in bytes: "plug VBUS".
pub const DRIVE_MAX: usize = 48;

/// Commands that show and write the firmware of the devices.
#[ww_trait(local = "Firmware")]
pub trait FirmwareApi {
    /// The latest release and how far each device of the last update is. Read it again while an update runs.
    #[effect(read)]
    fn status() -> Result<FirmwareStatus<'i>, FirmwareError<'i>>;

    /// What each device of `roles` records and drives now, all of which an update ends or switches off. Read it before
    /// `update`.
    #[effect(read)]
    fn uses(
        roles: MaxLen<RefVec<'i, Role<'i>>, UPDATE_DEVICES_MAX>,
    ) -> Result<MaxLen<RefVec<'i, DeviceUse<'i>>, UPDATE_DEVICES_MAX>, FirmwareError<'i>>;

    /// Looks the latest release up now, in the background; `status` shows what it found.
    #[effect(outbound)]
    fn check() -> Result<(), FirmwareError<'i>>;

    /// Writes `version`, the latest release as `status` tells it, to the devices of `roles`, one after another. It
    /// answers its number at once, and `status` shows how far it is; the first that fails stops those after it. The
    /// person is asked each time. Each device leaves the session until its new firmware runs, about a minute, with its
    /// power outputs off, and stays off afterwards. A device that records or drives something is refused with
    /// `InUse`, unless `anyway`. A device whose last write broke is finished from its bootloader. Never unplug a
    /// device that is being updated.
    #[effect(destructive, reset, outbound, persist)]
    fn update(
        roles: MaxLen<RefVec<'i, Role<'i>>, UPDATE_DEVICES_MAX>,
        version: MaxLen<&'i str, VERSION_MAX>,
        anyway: bool,
    ) -> Result<UpdateId, FirmwareError<'i>>;
}

/// An update of one or more devices, numbered by the session from 1.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct UpdateId(pub u32);

/// The latest release and the updates.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FirmwareStatus<'i> {
    /// Why this session updates no device; `None` when it can.
    pub cannot: Option<MaxLen<&'i str, TEXT_MAX>>,
    /// The latest release.
    pub latest: LatestFirmware<'i>,
    /// Whether an update runs: `update` is refused until it ends.
    pub is_updating: bool,
    /// The last update, whose devices are `updates`; `None` before the first.
    pub last: Option<UpdateId>,
    /// The devices of the last update in their order, also after it ended.
    pub updates: MaxLen<RefVec<'i, DeviceUpdate<'i>>, UPDATE_DEVICES_MAX>,
}

/// What is known of the latest release.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum LatestFirmware<'i> {
    /// Nobody looked it up yet: `check` does.
    Unasked,
    /// It is being looked up.
    Asked,
    /// It is known.
    Found(FirmwareRelease<'i>),
    /// It could not be looked up.
    NotFound {
        /// Why.
        why: MaxLen<&'i str, TEXT_MAX>,
    },
}

/// A released firmware.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FirmwareRelease<'i> {
    /// Its version, as `update` takes it.
    pub version: MaxLen<&'i str, VERSION_MAX>,
    /// The day it came out, "9 Dec 2026"; empty when the release does not tell.
    pub published: MaxLen<&'i str, PUBLISHED_MAX>,
    /// What is new in it, a sentence each.
    pub notes: MaxLen<RefVec<'i, MaxLen<&'i str, NOTE_MAX>>, NOTES_MAX>,
    /// How long an update to it takes, where that is known.
    pub takes: Option<Secs<u32>>,
}

/// What a device is used for at present.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DeviceUse<'i> {
    /// Its role.
    pub role: Role<'i>,
    /// Whether an open project records it.
    pub is_recorded: bool,
    /// What it powers or drives: "plug VBUS", "the relay".
    pub drives: MaxLen<RefVec<'i, MaxLen<&'i str, DRIVE_MAX>>, DRIVES_MAX>,
    /// Why it does not tell what it drives; `None` when it told. It then counts as used.
    pub untold: Option<MaxLen<&'i str, TEXT_MAX>>,
}

/// One device of an update.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DeviceUpdate<'i> {
    /// Its role.
    pub role: Role<'i>,
    /// Its serial number.
    pub serial: MaxLen<&'i str, SERIAL_MAX>,
    /// The version it gets.
    pub version: MaxLen<&'i str, VERSION_MAX>,
    /// How far its update is.
    pub stage: UpdateStage<'i>,
}

/// How far the update of a device is.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum UpdateStage<'i> {
    /// Its turn has not come.
    Waiting,
    /// A step is under way.
    At {
        /// The step.
        step: UpdateStep,
        /// How much of the image is in the flash.
        written: Bytes<u32>,
        /// The size of the image, once it is known.
        size: Option<Bytes<u32>>,
    },
    /// Its new firmware runs.
    Done {
        /// The version the device told.
        version: MaxLen<&'i str, VERSION_MAX>,
    },
    /// It stopped.
    Failed {
        /// The step that failed.
        step: UpdateStep,
        /// What is in the flash.
        flash: FlashLeft,
        /// Why it stopped.
        why: MaxLen<&'i str, TEXT_MAX>,
        /// What is left and what gets the device back.
        next: MaxLen<&'i str, TEXT_MAX>,
    },
    /// One before it failed: it keeps its old firmware.
    NotStarted,
}

/// The steps of an update, in their order.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum UpdateStep {
    /// The release is fetched, its signature, version and board are checked.
    Check,
    /// The device restarts into its bootloader.
    Restart,
    /// The image goes into the flash and is read back.
    Write,
    /// The new firmware starts and answers.
    Back,
}

/// What an update that failed left in the flash.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum FlashLeft {
    /// The old firmware is whole.
    Untouched,
    /// The old firmware is gone and the new one is not whole: the device waits in its bootloader.
    Partial,
    /// The new image is whole.
    Written,
}

/// Why a firmware command was refused.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum FirmwareError<'i> {
    /// An update runs: `status` shows it.
    Updating,
    /// The latest release is not that version, or was not looked up yet: call `check`, then take the version `status` tells.
    NotLatest,
    /// No role was given, or one twice.
    BadRoles,
    /// No device is connected under the role.
    NotConnected {
        /// The role.
        role: Role<'i>,
    },
    /// The device records or drives something, which the update ends: `uses` tells what. Stop that first, or update it
    /// `anyway`.
    InUse {
        /// The role of the first such device.
        role: Role<'i>,
        /// What it does, in words: "is recorded and drives plug VBUS".
        what: MaxLen<&'i str, TEXT_MAX>,
    },
}
ww_api::api_error!(FirmwareError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(FirmwareErrorOwned);

// By hand until shrink_wrap's MaxLen has Display (P2401#15dec-1455b); then the derive's `display` writes it.
#[cfg(feature = "std")]
impl core::fmt::Display for FirmwareErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Updating => f.write_str("a firmware update runs already: wait until it ends"),
            Self::NotLatest => f.write_str("that is not the latest release as it was last looked up: check it again"),
            Self::BadRoles => f.write_str("name each device once, and at least one"),
            Self::NotConnected { role } => write!(f, "no device is connected as {}", *role.0),
            Self::InUse { role, what } => write!(f, "{} {}: stop that first, or update it anyway", *role.0, **what),
            Self::Unknown(_) => f.write_str("the command was refused for a reason this program does not know"),
        }
    }
}

/// `Firmware`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::FirmwareApi, local_trait = "Firmware");
}
#[cfg(feature = "local")]
pub use local::{Firmware, FirmwareDyn};
