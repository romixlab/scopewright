//! The API of the test hub's device: wire_weaver generates its server only outside the crate that declares it.

use ww_api::prelude::*;
use ww_si::Timed;

/// The device behind the test hub.
#[ww_api_root]
pub trait HubTestDevice {
    /// What firmware runs.
    ww_impl!(firmware: ww_firmware_info::FirmwareInfo);
    /// The indicators, to find the device by.
    ww_impl!(indication: ww_indication::Indication);
    /// The clock that stamps the items of `level`.
    ww_impl!(clock: ww_timebase::Clock);
    /// A line's level at each change, by the device's clock.
    stream!(level: Timed<bool>);
    /// A count the device sends without a time.
    stream!(count: u32);
}
