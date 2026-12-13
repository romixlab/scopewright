//! The API of the test hub's device: wire_weaver generates its server only outside the crate that declares it.

use ww_api::prelude::*;

/// The device behind the test hub.
#[ww_api_root]
pub trait HubTestDevice {
    /// What firmware runs.
    ww_impl!(firmware: ww_firmware_info::FirmwareInfo);
    /// The indicators, to find the device by.
    ww_impl!(indication: ww_indication::Indication);
}
