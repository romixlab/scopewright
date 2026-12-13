//! The clock a device serves, `ww_timebase::Clock`: its time since boot, which its streams stamp their items with.

use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp};
use wire_weaver::call::Error;
use wire_weaver::ww_api::prelude::{DeserializeShrinkWrap as _, ShrinkWrapError};
use ww_self::{ApiBundleOwned, ApiLevelOwned};
use ww_si::exact_units::prefix::Nano;
use ww_si::{Nanos, Second};

/// The clock's trait and the crate that declares it.
const CLOCK: (&str, &str) = ("ww_timebase", "Clock");

/// Its method that tells the time.
const NOW: &str = "now";

/// The time of a device could not be read.
#[derive(Debug)]
pub enum ClockError {
    /// The device did not answer.
    Device(Error),
    /// The device's answer does not decode.
    Decode(ShrinkWrapError),
    /// The device answered with no whole number of nanoseconds since its boot.
    NotATime,
}

impl core::fmt::Display for ClockError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Device(_) => f.write_str("the device did not tell its time"),
            Self::Decode(e) => write!(f, "the device's time does not decode: {e:?}"),
            Self::NotATime => f.write_str("the device's time is no whole number of nanoseconds"),
        }
    }
}

impl core::error::Error for ClockError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Device(e) => Some(e),
            Self::Decode(_) | Self::NotATime => None,
        }
    }
}

/// The id of the method of `level` that tells the device's time; `None` for a level that is no clock.
pub(crate) fn now_method(api: &ApiBundleOwned, level: &ApiLevelOwned) -> Option<u32> {
    let krate = api.crate_name(level.crate_idx.0).ok()?;
    if (krate, level.trait_name.as_str()) != CLOCK {
        return None;
    }
    level.items.iter().find(|item| item.ident == NOW).map(|item| item.id.0)
}

/// The time since the boot of `device`, whose clock tells it at `path`
/// ([DeviceStreams::clock](crate::DeviceStreams::clock)).
///
/// # Errors
///
/// [ClockError] when the device does not answer with a time.
pub async fn device_time(device: &(impl ByPath + ?Sized), cx: &CallContext, path: &[u32]) -> Result<Nanos<u64>, ClockError> {
    let answer = device.request(cx, path, PathOp::Call(Vec::new())).await.map_err(ClockError::Device)?;
    let answer = answer.into_bytes().map_err(ClockError::Device)?;
    let now = Second::from_ww_bytes(&answer).map_err(ClockError::Decode)?;
    now.to_fixed::<Nano, u64, _>().ok_or(ClockError::NotATime)
}
