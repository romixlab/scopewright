//! What `session.sources.list` does not list, and why, as `session.sources.missing` tells it.

#[cfg(feature = "std")]
use sw_api_types::RoleOwned;
use sw_api_types::{Role, SOURCE_PATH_MAX};
use ww_api::prelude::*;

/// Most entries `session.sources.missing` lists.
pub const MISSING_MAX: usize = 64;

/// Longest text of why sources are missing, in bytes.
pub const MISSING_WHY_MAX: usize = 256;

/// Why a device, or a part of it, has no sources.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum MissingCause {
    /// The device is not connected now.
    NotConnected,
    /// The device was connected and sends nothing a recording could keep.
    Nothing,
    /// The device, or this part of it, did not tell its sources. Listing them again may help.
    Unread,
    /// The app does not know the definition of this part of the device's API. A newer app may.
    Undefined,
}

/// A device under a role, or a part of it, that has no sources in the list.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct MissingSources<'i> {
    /// The role of the device.
    pub role: Role<'i>,
    /// The part of the device's API that is missing; `None` for the whole device.
    pub path: Option<MaxLen<&'i str, SOURCE_PATH_MAX>>,
    /// The kind of reason.
    pub cause: MissingCause,
    /// The reason in words.
    pub why: MaxLen<&'i str, MISSING_WHY_MAX>,
}
