//! The requests the view makes of a device: by its role, through the session's `devices` mount, so each passes the
//! gate as any command does.

use core::fmt;
use std::sync::Arc;
use wire_weaver::by_path::{PathAnswer, PathOp};
use wire_weaver::call::Error;
use wire_weaver::observe::{Observation, ObserveProperty};
use wire_weaver::prelude::DeserializeShrinkWrapOwned as _;
use wire_weaver::ww_api::mount::{MountNameOwned, MountPresenceOwned};
use wire_weaver::ww_api::prelude::MaxLen;
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_self::ApiBundleOwned;

/// The command API the view calls: the session's root behind its gate, on the connection of the view's window.
pub type Api = sw_api::Caller;

/// Most indices of one array the view lists.
pub const INDICES_MAX: usize = 1_024;

/// What the role's slot holds.
#[derive(Debug, Clone)]
pub enum Reached {
    /// No device is connected under the role: the session has no such role, its device was never connected, or it
    /// was disconnected.
    Absent,
    /// The device is connected.
    Up {
        /// Its API's crate and version: "portwright_api 0.3.1".
        api: String,
        /// Its API's model, `None` when the device answers no introspection.
        model: Option<Arc<ApiBundleOwned>>,
    },
}

/// Why a request failed.
#[derive(Debug)]
pub enum DeviceError {
    /// No device was connected under the role in this session.
    NoSlot(String),
    /// The gate, the slot or the device refused it.
    Call(Error),
    /// The valid indices of an array came in bytes that are no list of them.
    Indices(wire_weaver::shrink_wrap::Error),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSlot(role) => write!(f, "no device is connected as {role}"),
            Self::Call(error) => write!(f, "{error}"),
            Self::Indices(error) => write!(f, "the array's indices came garbled: {error}"),
        }
    }
}

impl std::error::Error for DeviceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoSlot(_) => None,
            Self::Call(error) => Some(error),
            Self::Indices(error) => Some(error),
        }
    }
}

impl From<Error> for DeviceError {
    fn from(error: Error) -> Self {
        Self::Call(error)
    }
}

/// The index of the slot of `role`, `None` until a device was connected under it.
async fn slot_of(api: &Api, cx: &CallContext, role: &str) -> Result<Option<u32>, DeviceError> {
    let Ok(name) = MaxLen::new(role.to_owned()) else {
        return Ok(None);
    };
    Ok(api.devices_index_of(cx, MountNameOwned(name)).await?)
}

/// What the slot of `role` holds, with the model of its device's API.
///
/// # Errors
///
/// [DeviceError::Call] when the gate refuses to show it.
pub async fn reach(api: Api, role: String) -> Result<Reached, DeviceError> {
    let cx = api.cx();
    let Some(index) = slot_of(&api, &cx, &role).await? else {
        return Ok(Reached::Absent);
    };
    let slot = api.devices(&cx, index).await?;
    let MountPresenceOwned::Up { api: version, .. } = slot.presence(&cx).await? else {
        return Ok(Reached::Absent);
    };
    let v = &version.version;
    let named = format!("{} {}.{}.{}", version.crate_id, v.major.0, v.minor.0, v.patch.0);
    Ok(Reached::Up { api: named, model: slot.api(&cx).await? })
}

/// Does `op` at `path` of the API of the device of `role`.
///
/// # Errors
///
/// [DeviceError] when no device was connected under the role, the gate refuses or the device answers an error.
pub async fn request(api: Api, role: String, path: Vec<u32>, op: PathOp) -> Result<PathAnswer, DeviceError> {
    let cx = api.cx();
    let index = slot_of(&api, &cx, &role).await?.ok_or(DeviceError::NoSlot(role))?;
    let slot = api.devices(&cx, index).await?;
    Ok(slot.request(&cx, &path, op).await?)
}

/// Observes `properties`, each by its index in the trait level at `level` (`[]` for the root), of the device of `role`:
/// the value of each now, then its updates, until [Observation::updates] is dropped. Any number of callers share one
/// observation of a level on the wire, a recording among them.
///
/// # Errors
///
/// As [request]. A property the device does not let be observed is no error: it is in [Observation::refused].
pub async fn observe(api: Api, role: String, level: Vec<u32>, properties: Vec<ObserveProperty>) -> Result<Observation, DeviceError> {
    let answer = request(api, role, level, PathOp::Observe(properties)).await?;
    Ok(answer.into_observation()?)
}

/// The valid indices of the array at `path`, ascending, at most [INDICES_MAX].
///
/// # Errors
///
/// As [request], and [DeviceError::Indices] for an answer that is no list of indices.
pub async fn indices(api: Api, role: String, path: Vec<u32>) -> Result<Vec<u32>, DeviceError> {
    let bytes = request(api, role, path, PathOp::Read).await?.into_bytes()?;
    let valid = ValidIndicesOwned::from_ww_bytes_owned(&bytes).map_err(DeviceError::Indices)?;
    let mut listed: Vec<u32> = valid.iter().take(INDICES_MAX).collect();
    listed.sort_unstable();
    listed.dedup();
    Ok(listed)
}
