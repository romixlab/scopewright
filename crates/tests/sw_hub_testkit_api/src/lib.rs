//! The API of the test hub's device: wire_weaver generates its server only outside the crate that declares it.

use ww_api::prelude::*;
use ww_si::Timed;

/// The device behind the test hub.
#[ww_api_root]
pub trait HubTestDevice {
    /// What firmware runs.
    ww_impl!(firmware: ww_firmware_info::FirmwareInfo);
    /// Its board.
    ww_impl!(board: ww_board_info::BoardInfo);
    /// The indicators, to find the device by.
    ww_impl!(indication: ww_indication::Indication);
    /// The clock that stamps the items of `level`.
    ww_impl!(clock: ww_timebase::Clock);
    /// A line's level at each change, by the device's clock.
    stream!(level: Timed<bool>);
    /// A count the device sends without a time.
    stream!(count: u32);
    /// A part that can come without its definition.
    ww_impl!(drawer: Drawer);
}

/// A device whose clock a host steers.
#[ww_api_root]
pub trait SteeredTestDevice {
    /// The clock, with its `host_sync` group.
    ww_impl!(clock: ww_timebase::Clock);
}

/// A part of the device. `sw_hub_testkit::NetworkDevice::with_a_hole` sends its name alone, as firmware does whose crate
/// is not public.
#[ww_trait]
#[effect(read)]
pub trait Drawer {
    /// Whether the drawer opened or closed.
    stream!(moved: bool);
}
